<?php

namespace App\Http\Controllers\Projects;

use App\Actions\Issues\ChangeIssueState;
use App\Actions\Issues\CommentOnIssue;
use App\Enums\IssueStatus;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Http\Requests\ChangeIssueStateRequest;
use App\Models\Issue;
use App\Models\Project;
use App\Support\IssueStateChange;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Arr;
use Illuminate\Support\Facades\DB;
use Inertia\Inertia;

/**
 * The actions of the issue page and the bulk actions of the issue list.
 * Each one calls a shared action of App\Actions\Issues.
 */
class IssueStateController extends Controller
{
    use AuthorizesProjects;

    public const BULK_LIMIT = 100;

    /**
     * The status and the assignee endpoints take the same fields:
     * IssueStateChange::rules() lists them.
     */
    public function status(ChangeIssueStateRequest $request, Project $project, Issue $issue, ChangeIssueState $changeState): RedirectResponse
    {
        return $this->change($request, $issue, $changeState);
    }

    public function assign(ChangeIssueStateRequest $request, Project $project, Issue $issue, ChangeIssueState $changeState): RedirectResponse
    {
        return $this->change($request, $issue, $changeState);
    }

    public function comment(Request $request, Project $project, Issue $issue, CommentOnIssue $comment): RedirectResponse
    {
        $this->ensureCanView($request, $project);

        $input = $request->validate(['body' => ['required', 'string', 'max:'.CommentOnIssue::MAX_LENGTH]]);
        $comment->handle($issue, $request->user(), $input['body']);

        return back();
    }

    /**
     * Applies one IssueStateChange to at most 100 issues of the current page
     * in one transaction. Ids of another project are ignored. The toast
     * gives the number of issues of the project that the change applies to.
     */
    public function bulk(Request $request, Project $project, ChangeIssueState $changeState): RedirectResponse
    {
        $this->ensureCanView($request, $project);

        $input = $request->validate([
            'ids' => ['required', 'array', 'min:1', 'max:'.self::BULK_LIMIT],
            'ids.*' => ['integer'],
            ...IssueStateChange::rules(),
        ]);
        $change = IssueStateChange::from(Arr::except($input, 'ids'));

        $ids = array_values(array_unique(array_map(intval(...), $input['ids'])));
        sort($ids);

        $count = DB::transaction(function () use ($project, $ids, $request, $change, $changeState): int {
            // The lock takes the rows in the order of their id, so two bulk
            // changes always lock in the same order. Postgres detects a
            // deadlock with the ingest and stops one transaction. The
            // transaction then runs again, up to 3 attempts.
            $issues = $project->issues()->whereKey($ids)->orderBy('id')->lockForUpdate()->get();

            $changeState->recordActivityInOneInsert(function () use ($issues, $project, $request, $change, $changeState): void {
                foreach ($issues as $issue) {
                    $changeState->handle($issue->setRelation('project', $project), $request->user(), $change);
                }
            });

            return $issues->count();
        }, attempts: 3);

        $noun = $count === 1 ? 'issue' : 'issues';

        Inertia::flash('toast', ['type' => 'success', 'message' => match ($change->status) {
            IssueStatus::Resolved => "{$count} {$noun} resolved.",
            IssueStatus::Unresolved => "{$count} {$noun} unresolved.",
            IssueStatus::Muted => "{$count} {$noun} muted.",
            null => $change->assigneeId === null ? "Assignee removed from {$count} {$noun}." : "{$count} {$noun} assigned.",
        }]);

        return back();
    }

    private function change(ChangeIssueStateRequest $request, Issue $issue, ChangeIssueState $changeState): RedirectResponse
    {
        $change = $request->change();
        $issue = $changeState->handle($issue, $request->user(), $change);

        Inertia::flash('toast', ['type' => 'success', 'message' => match ($change->status) {
            IssueStatus::Resolved => $issue->resolved_in_release === null ? 'Issue resolved.' : "Issue resolved in {$issue->resolved_in_release}.",
            IssueStatus::Unresolved => 'Issue unresolved.',
            IssueStatus::Muted => 'Issue muted.',
            null => $issue->assigned_user_id === null ? 'Assignee removed.' : 'Issue assigned.',
        }]);

        return back();
    }
}
