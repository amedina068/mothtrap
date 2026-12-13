<?php

namespace App\Queries;

use App\Models\Project;

/**
 * The choices of the environment and the release filters of the issue list:
 * the visible environments and the newest 50 releases. An active value is
 * always a choice, also a hidden environment or an older release. It is
 * then the last choice.
 */
final class IssueFilterOptions
{
    public const RELEASE_LIMIT = 50;

    /**
     * @param  array<string, mixed>  $filters  The filters of IssueSearch.
     * @return array{environments: list<string>, releases: list<string>}
     */
    public static function for(Project $project, array $filters): array
    {
        return [
            'environments' => self::withActive(
                $project->environments()->where('is_hidden', false)->orderBy('name')->pluck('name')->all(),
                $filters['environment'] ?? null,
            ),
            'releases' => self::withActive(
                $project->releases()->orderByDesc('id')->limit(self::RELEASE_LIMIT)->pluck('version')->all(),
                $filters['release'] ?? null,
            ),
        ];
    }

    /**
     * @param  array<int, string>  $values
     * @return list<string>
     */
    private static function withActive(array $values, mixed $active): array
    {
        if (is_string($active) && $active !== '' && ! in_array($active, $values, true)) {
            $values[] = $active;
        }

        return array_values($values);
    }
}
