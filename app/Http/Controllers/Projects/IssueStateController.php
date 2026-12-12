<?php

namespace App\Http\Controllers\Projects;

use App\Actions\Issues\AssignIssue;
use App\Actions\Issues\ChangeIssueState;
use App\Actions\Issues\CommentOnIssue;
use App\Actions\Issues\MuteIssue;
use App\Actions\Issues\ResolveIssue;
use App\Actions\Issues\UnresolveIssue;
use App\Enums\IssueStatus;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Http\Requests\ChangeIssueStateRequest;
use App\Models\Issue;
use App\Models\Project;
use App\Models\User;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;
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
     * Resolves, mutes, opens or assigns many issues of the project.
     */
    public function bulk(Request $request, Project $project, AssignIssue $assign): RedirectResponse
    {
        $this->ensureCanView($request, $project);

        $input = $request->validate([
            'ids' => ['required', 'array', 'min:1', 'max:'.self::BULK_LIMIT],
            'ids.*' => ['integer'],
            'action' => ['required', Rule::in(['resolve', 'unresolve', 'mute', 'assign'])],
            'assignee_id' => ['nullable', 'integer'],
        ]);

        $issues = $project->issues()->whereIn('id', $input['ids'])->get();
        $assignee = $input['action'] === 'assign' ? $this->assignee($input['assignee_id'] ?? null) : null;

        DB::transaction(function () use ($issues, $input, $request, $assign, $assignee): void {
            foreach ($issues as $issue) {
                match ($input['action']) {
                    'resolve' => app(ResolveIssue::class)->handle($issue, $request->user()),
                    'unresolve' => app(UnresolveIssue::class)->handle($issue, $request->user()),
                    'mute' => app(MuteIssue::class)->handle($issue, $request->user()),
                    'assign' => $assign->handle($issue, $request->user(), $assignee),
                };
            }
        });

        $count = $issues->count();
        $noun = $count === 1 ? 'issue' : 'issues';

        Inertia::flash('toast', ['type' => 'success', 'message' => match ($input['action']) {
            'resolve' => "{$count} {$noun} resolved.",
            'unresolve' => "{$count} {$noun} unresolved.",
            'mute' => "{$count} {$noun} muted.",
            'assign' => "{$count} {$noun} assigned.",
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

    private function assignee(?int $id): ?User
    {
        if ($id === null) {
            return null;
        }

        return User::query()->find($id) ?? throw ValidationException::withMessages([
            'assignee_id' => 'The assignee must be a member of the organization of the project.',
        ]);
    }
}
