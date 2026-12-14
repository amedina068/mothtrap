<?php

namespace App\Http\Controllers\Api\V1;

use App\Actions\Issues\ChangeIssueState;
use App\Actions\Issues\CommentOnIssue;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Http\Requests\ChangeIssueStateRequest;
use App\Models\Event;
use App\Models\Issue;
use App\Models\IssueComment;
use App\Models\Project;
use App\Queries\IssueSearch;
use App\Support\IssueDetail;
use App\Support\Page;
use Dedoc\Scramble\Attributes\Group;
use Dedoc\Scramble\Attributes\QueryParameter;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;

#[Group('Issues', 'An issue is a group of events with the same fingerprint. Resolve, mute, assign and comment on issues.', weight: 2)]
class IssueController extends Controller
{
    use AuthorizesProjects;

    /**
     * List issues.
     *
     * Returns the issues of a project. The filters are the same as on the
     * dashboard. With no `status`, the list has the unresolved issues. The
     * order is descending. The list uses cursor pagination.
     */
    #[QueryParameter('status', 'unresolved, resolved, muted or all.', type: 'string', default: 'unresolved')]
    #[QueryParameter('level', 'One level: fatal, error, warning, info or debug.', type: 'string')]
    #[QueryParameter('environment', 'Only the issues with an event in this environment.', type: 'string')]
    #[QueryParameter('release', 'Only the issues with an event in this release.', type: 'string')]
    #[QueryParameter('tag', 'A tag as key:value, for example browser:Chrome. Only the issues with an event that has this tag. Send tag[] up to '.IssueSearch::MAX_TAGS.' times for issues with all the tags. The key ends at the first colon. Key at most '.IssueSearch::MAX_TAG_KEY.' characters, value at most '.IssueSearch::MAX_TAG_VALUE.'.', type: 'string')]
    #[QueryParameter('query', 'Text in the title or the culprit. The case does not matter.', type: 'string')]
    #[QueryParameter('sort', 'last_seen, first_seen, events or users.', type: 'string', default: 'last_seen')]
    #[QueryParameter('per_page', 'From 1 to 100.', type: 'int', default: 25)]
    #[QueryParameter('cursor', 'The `meta.next_cursor` or `meta.prev_cursor` value of another page.', type: 'string')]
    public function index(Request $request, Project $project): JsonResponse
    {
        $this->ensureCanView($request, $project);

        $issues = Page::cursorPaginate(
            IssueSearch::make($project, $request->only(['status', 'level', 'environment', 'release', 'tag', 'query', 'sort']))->with('assignee:id,name'),
            Page::perPage($request->query('per_page')),
            $request->query('cursor'),
        );

        return response()->json(Page::fromCursor($issues, collect($issues->items())->map(fn (Issue $issue): array => IssueDetail::issue($issue))->all()));
    }

    /**
     * Get an issue.
     *
     * Returns the issue with its latest event: the exception chain with the
     * frames of each exception (the most recent call first), the
     * breadcrumbs, the tags, the user, the request, the contexts and the
     * Laravel context. The stack trace of a message is one exception with no
     * type. Send `event` to get another event of the issue.
     */
    #[QueryParameter('event', 'The event id (a UUID) of another event of this issue.', type: 'string')]
    public function show(Request $request, Issue $issue): JsonResponse
    {
        $this->ensureCanView($request, $issue);

        $event = null;

        if (is_string($eventId = $request->query('event')) && $eventId !== '') {
            $event = $issue->events()->where('event_id', strtolower($eventId))->first();
            abort_if($event === null, 404);
        }

        return response()->json(['data' => IssueDetail::for($issue, $event)]);
    }

    /**
     * Update an issue.
     *
     * Changes the status or the assignee. Send `status` with `resolved`,
     * `unresolved` or `muted`. With `resolved`, send `in_release` to resolve
     * the issue in a release, or `in_next_release: true` for the latest
     * release of the issue. Send only one of the two. `in_release` with
     * `in_next_release: false` gets a 422, so send `in_next_release` only
     * when it is true. With `muted`, `muted_until` is optional and must be in
     * the future. Send `assignee_id` (the id of a member of the organization,
     * or null) to change the assignee. The dashboard and the MCP tools use
     * the same rules.
     */
    public function update(ChangeIssueStateRequest $request, Issue $issue, ChangeIssueState $changeState): JsonResponse
    {
        $issue = $changeState->handle($issue, $request->user(), $request->change());

        return response()->json(['data' => IssueDetail::issue($issue)]);
    }

    /**
     * List comments.
     *
     * Returns the comments of an issue, oldest first. This list has no
     * pagination.
     */
    public function comments(Request $request, Issue $issue): JsonResponse
    {
        $this->ensureCanView($request, $issue);

        return response()->json([
            'data' => $issue->comments()->with('user:id,name')->orderBy('id')->get()
                ->map(fn (IssueComment $comment): array => self::commentData($comment))->all(),
        ]);
    }

    /**
     * Comment on an issue.
     *
     * Adds a plain text comment of 1 to 10,000 characters as the token user.
     * Each request adds a new comment. The same body two times makes two
     * comments. If a request times out, list the comments before you send it
     * again.
     */
    public function comment(Request $request, Issue $issue, CommentOnIssue $commentOnIssue): JsonResponse
    {
        $this->ensureCanView($request, $issue);

        $input = $request->validate(['body' => ['required', 'string', 'max:'.CommentOnIssue::MAX_LENGTH]]);
        $comment = $commentOnIssue->handle($issue, $request->user(), $input['body']);

        return response()->json(['data' => self::commentData($comment)], 201);
    }

    /**
     * List events.
     *
     * Returns the stored events of an issue, newest first, with no payload.
     * Get the full event with the `event` parameter of "Get an issue". The
     * list uses cursor pagination.
     */
    #[QueryParameter('per_page', 'From 1 to 100.', type: 'int', default: 25)]
    #[QueryParameter('cursor', 'The `meta.next_cursor` or `meta.prev_cursor` value of another page.', type: 'string')]
    public function events(Request $request, Issue $issue): JsonResponse
    {
        $this->ensureCanView($request, $issue);

        $events = Page::cursorPaginate(
            $issue->events()->getQuery()
                ->select(['id', 'project_id', 'issue_id', 'event_id', 'received_at', 'occurred_at', 'environment', 'release', 'level', 'platform', 'user_id', 'payload_size'])
                ->orderByDesc('id'),
            Page::perPage($request->query('per_page')),
            $request->query('cursor'),
        );

        return response()->json(Page::fromCursor($events, collect($events->items())->map(fn (Event $event): array => self::eventData($event))->all()));
    }

    /**
     * @return array{id: int, body: string, user: array{id: int, name: string}|null, created_at: string|null}
     */
    private static function commentData(IssueComment $comment): array
    {
        return [
            'id' => $comment->id,
            'body' => $comment->body,
            'user' => $comment->user === null ? null : ['id' => $comment->user->id, 'name' => $comment->user->name],
            'created_at' => IssueDetail::time($comment->created_at),
        ];
    }

    /**
     * @return array{event_id: string, issue_id: int, received_at: string|null, occurred_at: string|null, environment: string|null, release: string|null, level: string, platform: string|null, user_id: string|null, payload_size: int}
     */
    public static function eventData(Event $event): array
    {
        return [
            'event_id' => $event->event_id,
            'issue_id' => $event->issue_id,
            'received_at' => IssueDetail::time($event->received_at),
            'occurred_at' => IssueDetail::time($event->occurred_at),
            'environment' => $event->environment,
            'release' => $event->release,
            'level' => $event->level->value,
            'platform' => $event->platform,
            'user_id' => $event->user_id,
            'payload_size' => $event->payload_size,
        ];
    }
}
