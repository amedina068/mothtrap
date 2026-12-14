<?php

namespace App\Support;

use App\Models\Project;
use App\Models\Release;
use Carbon\CarbonImmutable;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\DB;

/**
 * The numbers of each release: the first and the last stored event, the
 * count of stored events, and the issues that the release started. The
 * dashboard and the REST API use it.
 */
final class ReleaseSummary
{
    /**
     * @param  Collection<int, Release>  $releases
     * @return list<array{id: int, version: string, created_at: string|null, first_event: string|null, last_event: string|null, events: int, new_issues: int}>
     */
    public static function for(Project $project, Collection $releases): array
    {
        $versions = $releases->pluck('version')->all();

        if ($versions === []) {
            return [];
        }

        // The (project_id, release) index of events serves this query.
        $events = DB::table('events')
            ->select('release', DB::raw('min(received_at) as first_event'), DB::raw('max(received_at) as last_event'), DB::raw('count(*) as total'))
            ->where('project_id', $project->id)
            ->whereIn('release', $versions)
            ->groupBy('release')
            ->get()
            ->keyBy('release');

        $newIssues = DB::table('issues')
            ->where('project_id', $project->id)
            ->whereIn('first_release', $versions)
            ->groupBy('first_release')
            ->selectRaw('first_release, count(*) as aggregate')
            ->pluck('aggregate', 'first_release');

        return $releases->map(function (Release $release) use ($events, $newIssues): array {
            $row = $events[$release->version] ?? null;

            return [
                'id' => $release->id,
                'version' => $release->version,
                'created_at' => IssueDetail::time($release->created_at),
                'first_event' => self::time($row?->first_event),
                'last_event' => self::time($row?->last_event),
                'events' => (int) ($row->total ?? 0),
                'new_issues' => (int) ($newIssues[$release->version] ?? 0),
            ];
        })->values()->all();
    }

    private static function time(mixed $value): ?string
    {
        return $value === null ? null : IssueDetail::time(CarbonImmutable::parse((string) $value, 'UTC'));
    }
}
