<?php

namespace App\Queries;

use App\Enums\IssueStatus;
use App\Models\Issue;
use App\Support\IssueDetail;
use Carbon\CarbonImmutable;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Support\Facades\DB;
use Throwable;

/**
 * The count of the issues of the list filters that got an event after
 * `since`. The issue list polls it to show "N new events".
 *
 * The count stops at LIMIT, and the UI shows LIMIT as "100+". So the index
 * (project_id, status, last_seen) reads at most LIMIT issues for each status,
 * and never all the issues of the project.
 */
final class FreshIssueCount
{
    public const LIMIT = 101;

    /** The oldest `since`, in hours before now. */
    public const MAX_AGE_HOURS = 24;

    /**
     * @param  array<string, mixed>  $filters  The filters of IssueSearch.
     * @param  Builder<Issue>  $search  IssueSearch::make() of the same filters.
     */
    public static function count(array $filters, Builder $search, mixed $since): int
    {
        $since = self::since($since);

        if ($since === null) {
            return 0;
        }

        $query = (clone $search)->reorder()->toBase()
            ->selectRaw('1')
            ->where('issues.last_seen', '>', $since)
            ->limit(self::LIMIT);

        // IssueSearch adds no status filter for "all". An explicit list lets
        // the index read one range for each status.
        if (($filters['status'] ?? null) === IssueSearch::ALL_STATUSES) {
            $query->whereIn('issues.status', array_map(fn (IssueStatus $status): string => $status->value, IssueStatus::cases()));
        }

        return DB::query()->fromSub($query, 'fresh')->count();
    }

    /**
     * The server time that the client sends back as `since`, one second
     * before now. last_seen has no fractions of a second, so an event in
     * the same second as the list query counts as fresh. The pill can then
     * show an issue that the list already has, but it never misses one.
     */
    public static function asOf(): string
    {
        return IssueDetail::time(CarbonImmutable::now()->subSecond());
    }

    /**
     * Reads `since` in the format of asOf(), clamped to at most
     * MAX_AGE_HOURS back and not after now. Any other value is no `since`.
     */
    private static function since(mixed $since): ?CarbonImmutable
    {
        if (! is_string($since)) {
            return null;
        }

        try {
            $time = CarbonImmutable::createFromFormat('!'.IssueDetail::TIME_FORMAT, $since, 'UTC');
        } catch (Throwable) {
            return null;
        }

        // A date such as 2026-13-45 rolls over into another date.
        if (! $time instanceof CarbonImmutable || $time->format(IssueDetail::TIME_FORMAT) !== $since) {
            return null;
        }

        $now = CarbonImmutable::now('UTC');

        return $time->max($now->subHours(self::MAX_AGE_HOURS))->min($now);
    }
}
