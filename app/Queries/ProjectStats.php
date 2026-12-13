<?php

namespace App\Queries;

use App\Enums\IssueStatus;
use App\Support\IssueDetail;
use Carbon\CarbonImmutable;
use Illuminate\Support\Facades\DB;

/**
 * The counts on each card of the project list. The list sends them as a
 * deferred prop, so the project names show before these queries end.
 */
class ProjectStats
{
    /**
     * @param  list<int>  $projectIds
     * @return list<array{id: int, unresolved_count: int, events_24h: int, sparkline: list<int>, last_seen: string|null}>
     */
    public function forProjects(array $projectIds): array
    {
        $unresolved = DB::table('issues')
            ->whereIn('project_id', $projectIds)
            ->where('status', IssueStatus::Unresolved->value)
            ->groupBy('project_id')
            ->selectRaw('project_id, count(*) as aggregate')
            ->pluck('aggregate', 'project_id');

        $lastSeen = DB::table('issues')
            ->whereIn('project_id', $projectIds)
            ->groupBy('project_id')
            ->selectRaw('project_id, max(last_seen) as aggregate')
            ->pluck('aggregate', 'project_id');

        $sparklines = $this->sparklines($projectIds);

        return array_map(fn (int $id): array => [
            'id' => $id,
            'unresolved_count' => (int) ($unresolved[$id] ?? 0),
            'events_24h' => array_sum($sparklines[$id]),
            'sparkline' => $sparklines[$id],
            'last_seen' => isset($lastSeen[$id]) ? IssueDetail::time(CarbonImmutable::parse((string) $lastSeen[$id], 'UTC')) : null,
        ], $projectIds);
    }

    /**
     * The events of the last 24 hours of each project, from the hourly
     * counts, oldest hour first.
     *
     * @param  list<int>  $projectIds
     * @return array<int, list<int>>
     */
    private function sparklines(array $projectIds): array
    {
        $start = CarbonImmutable::now('UTC')->startOfHour()->subHours(23);
        $result = array_fill_keys($projectIds, array_fill(0, 24, 0));

        if ($projectIds === []) {
            return $result;
        }

        DB::table('issue_hourly_counts')
            ->select('project_id', 'hour', DB::raw('sum(count) as total'))
            ->whereIn('project_id', $projectIds)
            ->where('hour', '>=', $start->format('Y-m-d H:i:s'))
            ->groupBy('project_id', 'hour')
            ->get()
            ->each(function (object $row) use (&$result, $start): void {
                $index = (int) $start->diffInHours(CarbonImmutable::parse((string) $row->hour, 'UTC'));

                if ($index >= 0 && $index < 24) {
                    $result[(int) $row->project_id][$index] += (int) $row->total;
                }
            });

        return array_map(array_values(...), $result);
    }
}
