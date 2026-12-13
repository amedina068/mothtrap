<?php

namespace App\Queries;

use App\Models\Issue;
use App\Models\Project;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Support\Arr;
use Illuminate\Support\Facades\Cache;

/**
 * The count of the issues that match the filters of the issue list. On
 * Postgres with 1M issues, a text search count took about 400 ms and a page
 * of rows took 2 ms. So the list keeps each total for TTL seconds.
 *
 * The cache key has a version for each project. A state change from the
 * dashboard, the API or MCP increments it, so the next total counts again.
 * A new issue from the ingest can show in the total up to TTL seconds late.
 */
final class IssueTotal
{
    public const TTL = 30;

    /**
     * @param  array<string, mixed>  $filters  The filters of IssueSearch. The sort does not change the total.
     * @param  Builder<Issue>  $search
     */
    public static function count(Project $project, array $filters, Builder $search): int
    {
        // tag=a:1, tag[]=a:1 and the same tags in another order are one entry.
        $tags = IssueSearch::tags($filters['tag'] ?? null);
        sort($tags);
        $filters['tag'] = $tags;

        $version = (int) Cache::get(self::versionKey($project->id), 0);
        $key = "project:{$project->id}:issues:count:{$version}:".hash('xxh128', serialize(Arr::except($filters, 'sort')));

        return (int) Cache::remember($key, self::TTL, fn (): int => (clone $search)->count());
    }

    /**
     * Makes the cached totals of the project old. Call it after the commit
     * of a state change, so a new total never counts the old state.
     */
    public static function forget(int $projectId): void
    {
        Cache::add(self::versionKey($projectId), 0);
        Cache::increment(self::versionKey($projectId));
    }

    private static function versionKey(int $projectId): string
    {
        return "project:{$projectId}:issues:version";
    }
}
