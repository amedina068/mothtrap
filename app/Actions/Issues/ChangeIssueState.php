<?php

namespace App\Actions\Issues;

use App\Enums\IssueStatus;
use App\Models\Issue;
use App\Models\User;
use App\Queries\IssueTotal;
use App\Support\IssueStateChange;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\ValidationException;

/**
 * Applies one IssueStateChange to an issue. The action locks the row, reads
 * the state again and writes only the state columns that change. It never
 * writes the columns of the Rust ingest. Each changed part (the status or
 * the assignee) writes one activity row. A change that changes no column
 * writes nothing.
 *
 * Undo is a plain change with only the fields of the first change. The
 * last change wins.
 */
class ChangeIssueState
{
    use RecordsIssueActivity;

    public function __construct(private readonly ResolveAssignee $resolveAssignee) {}

    public function handle(Issue $issue, User $actor, IssueStateChange $change): Issue
    {
        Gate::forUser($actor)->authorize('update', $issue);

        $assignee = $change->assigneeId === null ? null : $this->resolveAssignee->handle($issue->project, $change->assigneeId);

        return DB::transaction(function () use ($issue, $actor, $change, $assignee): Issue {
            $current = Issue::query()->lockForUpdate()->findOrFail($issue->id);
            $issue->setRawAttributes($current->getAttributes(), sync: true);

            if ($change->inNextRelease && $issue->last_release === null) {
                throw ValidationException::withMessages(['in_next_release' => 'The issue has no release. Resolve it with no release.']);
            }

            $columns = $issue->forceFill($this->stateColumns($change, $assignee))->getDirty();
            $issue->discardChanges();

            if ($change->inNextRelease) {
                // One UPDATE reads the release in the database, so a release
                // that the ingest writes at this time is not lost.
                $columns['resolved_in_release'] = DB::raw('last_release');
            }

            if ($columns === []) {
                return $issue;
            }

            Issue::query()->whereKey($issue->id)->update($columns);
            $issue->refresh();
            DB::afterCommit(fn () => IssueTotal::forget($issue->project_id));

            $statusColumns = array_diff_key($columns, ['assigned_user_id' => true]);

            if ($change->status !== null && $statusColumns !== []) {
                $this->recordStatus($issue, $actor, $change->status);
            }

            if (array_key_exists('assigned_user_id', $columns)) {
                $assignee === null
                    ? $this->recordActivity($issue, $actor, 'unassigned')
                    : $this->recordActivity($issue, $actor, 'assigned', ['assignee_id' => $assignee->id, 'assignee_name' => $assignee->name]);
                $issue->setRelation('assignee', $assignee);
            }

            return $issue;
        });
    }

    /**
     * The state columns that the change sets. The release of "resolve in the
     * next release" is not here: the UPDATE reads it in the database.
     *
     * @return array<string, mixed>
     */
    private function stateColumns(IssueStateChange $change, ?User $assignee): array
    {
        $columns = match ($change->status) {
            IssueStatus::Resolved => [
                'status' => IssueStatus::Resolved,
                'is_regression' => false,
                'resolved_at' => now(),
                'resolved_in_release' => $change->inRelease,
                'muted_until' => null,
            ],
            IssueStatus::Unresolved => [
                'status' => IssueStatus::Unresolved,
                'resolved_at' => null,
                'resolved_in_release' => null,
                'muted_until' => null,
            ],
            IssueStatus::Muted => [
                'status' => IssueStatus::Muted,
                'muted_until' => $change->mutedUntil,
            ],
            null => [],
        };

        if ($change->inNextRelease) {
            unset($columns['resolved_in_release']);
        }

        if ($change->changesAssignee) {
            $columns['assigned_user_id'] = $assignee?->id;
        }

        return $columns;
    }

    private function recordStatus(Issue $issue, User $actor, IssueStatus $status): void
    {
        match ($status) {
            IssueStatus::Resolved => $issue->resolved_in_release === null
                ? $this->recordActivity($issue, $actor, 'resolved')
                : $this->recordActivity($issue, $actor, 'resolved_in_release', ['release' => $issue->resolved_in_release]),
            IssueStatus::Unresolved => $this->recordActivity($issue, $actor, 'unresolved'),
            IssueStatus::Muted => $this->recordActivity($issue, $actor, 'muted', $issue->muted_until === null ? null : [
                'until' => $issue->muted_until->utc()->format('Y-m-d\TH:i:s\Z'),
            ]),
        };
    }
}
