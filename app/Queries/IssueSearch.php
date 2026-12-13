<?php

namespace App\Queries;

use App\Enums\IssueStatus;
use App\Enums\Level;
use App\Models\Issue;
use App\Models\Project;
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
 * - `query`: text in the title or the culprit. The case does not matter.
 * - `sort`: `last_seen` (the default), `first_seen`, `events`, or `users`.
 *   The order is always descending.
 *
 * An empty value is no filter. A bad value throws a ValidationException.
 */
final class IssueSearch
{
    public const STATUSES = ['unresolved', 'resolved', 'muted', 'all'];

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

        if ($status !== 'all') {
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
     * @return array{status?: string, level?: list<string>, environment?: string|null, release?: string|null, query?: string|null, sort?: string}
     */
    private static function validate(array $filters): array
    {
        $filters = array_map(fn (mixed $value): mixed => is_string($value) ? (trim($value) === '' ? null : trim($value)) : $value, $filters);

        if (is_string($filters['level'] ?? null)) {
            $filters['level'] = [$filters['level']];
        }

        $validated = Validator::make($filters, [
            'status' => ['nullable', Rule::in(self::STATUSES)],
            'level' => ['nullable', 'array'],
            'level.*' => [Rule::enum(Level::class)],
            'environment' => ['nullable', 'string', 'max:64'],
            'release' => ['nullable', 'string', 'max:200'],
            'query' => ['nullable', 'string', 'max:200'],
            'sort' => ['nullable', Rule::in(array_keys(self::SORTS))],
        ])->validate();

        $validated['level'] = array_values(array_unique($validated['level'] ?? []));

        return array_filter($validated, fn (mixed $value): bool => $value !== null);
    }
}
