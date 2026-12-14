<?php

namespace App\Queries;

use App\Enums\IssueStatus;
use App\Enums\Level;
use App\Models\Issue;
use App\Models\Project;
use Closure;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Query\Builder as QueryBuilder;
use Illuminate\Support\Facades\Validator;
use Illuminate\Validation\Rule;

/**
 * The issue search of a project. The dashboard, the REST API and the MCP
 * tools use it, so the filters are the same everywhere.
 *
 * The filter keys:
 *
 * - `status`: `unresolved` (the default), `resolved`, `muted`, or `all`.
 * - `level`: one level or a list of levels.
 * - `environment`, `release`: the issues with at least one event in this
 *   environment or release. The filters read the pair tables
 *   `issue_environments` and `issue_releases`, not the events.
 * - `tag`: `key:value`, or a list of at most 3. The issues with at least
 *   one event that has the tag. The key ends at the first colon, so a key
 *   with a colon cannot be a filter. A list must match all of its tags.
 * - `query`: text in the title or the culprit. The case does not matter.
 * - `sort`: `last_seen` (the default), `first_seen`, `events`, or `users`.
 *   The order is always descending.
 *
 * An empty value is no filter. A bad value throws a ValidationException.
 */
final class IssueSearch
{
    /** The status filter value that shows the issues of every status. */
    public const ALL_STATUSES = 'all';

    public const STATUSES = ['unresolved', 'resolved', 'muted', self::ALL_STATUSES];

    public const MAX_TAGS = 3;

    /** The limits of the Rust ingest, in characters. */
    public const MAX_TAG_KEY = 64;

    public const MAX_TAG_VALUE = 200;

    public const SORTS = [
        'last_seen' => 'last_seen',
        'first_seen' => 'first_seen',
        'events' => 'times_seen',
        'users' => 'users_seen',
    ];

    /**
     * The pair table of each filter column.
     */
    private const PAIR_TABLES = [
        'environment' => 'issue_environments',
        'release' => 'issue_releases',
    ];

    /**
     * @param  array<string, mixed>  $filters
     * @return Builder<Issue>
     */
    public static function make(Project $project, array $filters): Builder
    {
        $filters = self::validate($filters);

        $query = Issue::query()->where('issues.project_id', $project->id);

        $status = $filters['status'] ?? IssueStatus::Unresolved->value;

        if ($status !== self::ALL_STATUSES) {
            $query->where('issues.status', $status);
        }

        if (($filters['level'] ?? []) !== []) {
            $query->whereIn('issues.level', $filters['level']);
        }

        foreach (self::PAIR_TABLES as $column => $table) {
            if (($filters[$column] ?? null) !== null) {
                // One probe of the pair index for each issue, not a read of
                // the events. The pair has the project_id, so the index
                // (project_id, value, issue_id) also serves the probe. Do
                // not change it to whereIn: on SQLite, a common value then
                // sorts every matching issue for one page (75 ms against
                // 0.3 ms at 200,000 issues). Postgres plans both the same.
                $query->whereExists(fn (QueryBuilder $pairs) => $pairs
                    ->selectRaw('1')
                    ->from($table)
                    ->whereColumn("{$table}.issue_id", 'issues.id')
                    ->where("{$table}.project_id", $project->id)
                    ->where("{$table}.{$column}", $filters[$column]));
            }
        }

        foreach ($filters['tag'] ?? [] as [$key, $value]) {
            // An exact match, so % and _ are text. For a common tag, Postgres
            // probes the index (issue_id, key, value) for each issue of the
            // page. For a rare tag, it reads the few matching rows from the
            // index (project_id, key, value) first. That index needs the
            // project_id: without it, a rare tag took 424 ms against 0.4 ms
            // at 1M issues and 10M tags.
            $query->whereExists(fn (QueryBuilder $tags) => $tags
                ->selectRaw('1')
                ->from('event_tags')
                ->whereColumn('event_tags.issue_id', 'issues.id')
                ->where('event_tags.project_id', $project->id)
                ->where('event_tags.key', $key)
                ->where('event_tags.value', $value));
        }

        if (($filters['query'] ?? null) !== null) {
            // The escape character is "!", not a backslash. PDO on PHP 8.3
            // reads a backslash in the SQL as an escape and loses the next
            // placeholder on Postgres.
            $pattern = '%'.str_replace(['!', '%', '_'], ['!!', '!%', '!_'], mb_strtolower($filters['query'])).'%';

            $query->where(function (Builder $query) use ($pattern): void {
                $query->whereRaw("lower(issues.title) like ? escape '!'", [$pattern])
                    ->orWhereRaw("lower(issues.culprit) like ? escape '!'", [$pattern]);
            });
        }

        $sort = self::SORTS[$filters['sort'] ?? 'last_seen'];

        return $query->orderByDesc("issues.{$sort}")->orderByDesc('issues.id');
    }

    /**
     * @param  array<string, mixed>  $filters
     * @return array{status?: string, level?: list<string>, environment?: string|null, release?: string|null, tag?: list<array{0: string, 1: string}>, query?: string|null, sort?: string}
     */
    private static function validate(array $filters): array
    {
        $filters = array_map(fn (mixed $value): mixed => is_string($value) ? (trim($value) === '' ? null : trim($value)) : $value, $filters);

        if (is_string($filters['level'] ?? null)) {
            $filters['level'] = [$filters['level']];
        }

        $filters['tag'] = self::tagList($filters['tag'] ?? null);

        $validated = Validator::make($filters, [
            'status' => ['nullable', Rule::in(self::STATUSES)],
            'level' => ['nullable', 'array'],
            'level.*' => [Rule::enum(Level::class)],
            'environment' => ['nullable', 'string', 'max:64'],
            'release' => ['nullable', 'string', 'max:200'],
            'tag' => ['nullable', 'array', 'max:'.self::MAX_TAGS],
            'tag.*' => ['string', self::validTag(...)],
            'query' => ['nullable', 'string', 'max:200'],
            'sort' => ['nullable', Rule::in(array_keys(self::SORTS))],
        ], [
            'status' => self::oneOf('status', self::STATUSES),
            'level.*' => self::oneOf('level', array_column(Level::cases(), 'value')),
            'sort' => self::oneOf('sort', array_keys(self::SORTS)),
        ], ['level.*' => 'level', 'tag.*' => 'tag'])->validate();

        $validated['level'] = array_values(array_unique($validated['level'] ?? []));
        $validated['tag'] = array_values(array_unique(array_map(self::parseTag(...), $validated['tag'] ?? []), SORT_REGULAR));

        return array_filter($validated, fn (mixed $value): bool => $value !== null);
    }

    /**
     * The message for a value that is not in the list. It names the filter
     * and gives the values that it accepts.
     *
     * @param  list<string>  $values
     */
    private static function oneOf(string $filter, array $values): string
    {
        return "The {$filter} must be one of: ".implode(', ', $values).'.';
    }

    /**
     * The tag filters as trimmed `key:value` strings in the order of the
     * input, with no repeats. A value that is not a string or a list gives
     * no tags. The issue list shows them as the active filters.
     *
     * @return list<string>
     */
    public static function tags(mixed $tag): array
    {
        $tags = self::tagList($tag);
        $tags = is_array($tags) ? array_filter($tags, is_string(...)) : [];

        return array_values(array_unique(array_map(fn (string $tag): string => implode(':', self::parseTag($tag)), $tags)));
    }

    /**
     * One string is a list of one tag. An empty tag is no filter, as an
     * empty value of the other filter keys.
     */
    private static function tagList(mixed $tag): mixed
    {
        if (is_string($tag)) {
            $tag = [$tag];
        }

        if (! is_array($tag)) {
            return $tag;
        }

        return array_values(array_filter($tag, fn (mixed $value): bool => $value !== null && ! (is_string($value) && trim($value) === '')));
    }

    /**
     * Splits `key:value` at the first colon and trims both parts.
     *
     * @return array{0: string, 1: string}
     */
    private static function parseTag(string $tag): array
    {
        $parts = explode(':', $tag, 2);

        return [trim($parts[0]), trim($parts[1] ?? '')];
    }

    private static function validTag(string $attribute, mixed $tag, Closure $fail): void
    {
        if (! is_string($tag)) {
            return;
        }

        [$key, $value] = self::parseTag($tag);

        if (! str_contains($tag, ':') || $key === '' || $value === '') {
            $fail('A tag filter must be key:value.');
        } elseif (mb_strlen($key) > self::MAX_TAG_KEY) {
            $fail('A tag key must have at most '.self::MAX_TAG_KEY.' characters.');
        } elseif (mb_strlen($value) > self::MAX_TAG_VALUE) {
            $fail('A tag value must have at most '.self::MAX_TAG_VALUE.' characters.');
        }
    }
}
