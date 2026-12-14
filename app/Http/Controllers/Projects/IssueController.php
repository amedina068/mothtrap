<?php

namespace App\Http\Controllers\Projects;

use App\Enums\IssueStatus;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Event;
use App\Models\Issue;
use App\Models\IssueActivity;
use App\Models\IssueComment;
use App\Models\Project;
use App\Models\User;
use App\Queries\FreshIssueCount;
use App\Queries\IssueFilterOptions;
use App\Queries\IssueSearch;
use App\Queries\IssueTotal;
use App\Support\IssueCharts;
use App\Support\IssueDetail;
use App\Support\Page;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Str;
use Illuminate\Validation\ValidationException;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The issue list and the issue page of a project.
 */
class IssueController extends Controller
{
    use AuthorizesProjects;

    public const PER_PAGE = 50;

    public const ACTIVITY_LIMIT = 100;

    public function index(Request $request, Project $project): Response|RedirectResponse
    {
        $this->ensureCanView($request, $project);

        $filters = [
            'status' => (string) $request->query('status', 'unresolved'),
            'level' => $request->query('level'),
            'environment' => $request->query('environment'),
            'release' => $request->query('release'),
            'tag' => $request->query('tag'),
            'query' => $request->query('query'),
            'sort' => (string) $request->query('sort', 'last_seen'),
        ];

        try {
            // make() checks the filters and runs no query.
            $search = IssueSearch::make($project, $filters);
        } catch (ValidationException $exception) {
            // A bad value in the URL shows the default list with a notice.
            $filter = Str::before((string) array_key_first($exception->errors()), '.');
            Inertia::flash('toast', ['type' => 'warning', 'message' => "The {$filter} filter is not valid. The list shows the unresolved issues."]);

            return redirect()->route('projects.issues.index', $project);
        }

        // Each prop with a query is a closure or a deferred prop. A partial
        // reload then runs only the queries of the props that it asks for.
        return Inertia::render('issues/Index', [
            'project' => ['id' => $project->id, 'name' => $project->name],
            'filters' => [
                'status' => $filters['status'],
                'level' => is_string($filters['level']) ? $filters['level'] : '',
                'environment' => is_string($filters['environment']) ? $filters['environment'] : '',
                'release' => is_string($filters['release']) ? $filters['release'] : '',
                'tag' => IssueSearch::tags($filters['tag']),
                'query' => is_string($filters['query']) ? $filters['query'] : '',
                'sort' => $filters['sort'],
            ],
            'issues' => fn (): array => $this->issueRows($search),
            'issues_total' => Inertia::defer(fn (): int => IssueTotal::count($project, $filters, $search), 'total'),
            'statusCounts' => Inertia::defer(fn (): array => $this->statusCounts($project), 'counts'),
            'filters_options' => Inertia::defer(fn (): array => IssueFilterOptions::for($project, $filters), 'options'),
            'members' => Inertia::defer(fn (): array => $this->members($project), 'options'),
            // The client polls `fresh` with `since` set to this `as_of`.
            'as_of' => FreshIssueCount::asOf(),
            'fresh' => Inertia::optional(fn (): int => FreshIssueCount::count($filters, $search, $request->query('since'))),
        ]);
    }

    public function show(Request $request, Project $project, Issue $issue): Response
    {
        $this->ensureCanView($request, $project);

        $event = null;

        if (is_string($eventId = $request->query('event')) && $eventId !== '') {
            $event = Event::query()
                ->where('project_id', $project->id)
                ->where('issue_id', $issue->id)
                ->where('event_id', strtolower($eventId))
                ->first();

            abort_if($event === null, 404);
        }

        return Inertia::render('issues/Show', [
            'project' => ['id' => $project->id, 'name' => $project->name],
            'detail' => IssueDetail::for($issue, $event),
            'chart' => IssueCharts::forIssue($issue->id),
            'activity' => $this->activity($issue),
            'members' => $this->members($project),
            'can' => ['update' => Gate::allows('update', $issue)],
        ]);
    }

    /**
     * One page of the issue list with no total. The `issues_total` prop
     * counts the matches after the rows show.
     *
     * @param  Builder<Issue>  $search
     * @return array<string, mixed>
     */
    private function issueRows(Builder $search): array
    {
        $issues = (clone $search)->with('assignee:id,name')->simplePaginate(self::PER_PAGE);
        $sparklines = IssueCharts::sparklines($issues->getCollection()->modelKeys());

        return Page::fromSimple($issues, $issues->getCollection()->map(fn (Issue $issue): array => [
            'id' => $issue->id,
            'title' => $issue->title,
            'culprit' => $issue->culprit,
            'level' => $issue->level->value,
            'status' => $issue->status->value,
            'is_regression' => $issue->is_regression,
            'resolved_in_release' => $issue->resolved_in_release,
            'muted_until' => IssueDetail::time($issue->muted_until),
            'times_seen' => $issue->times_seen,
            'users_seen' => $issue->users_seen,
            'first_seen' => IssueDetail::time($issue->first_seen),
            'last_seen' => IssueDetail::time($issue->last_seen),
            'assignee' => $issue->assignee === null ? null : ['id' => $issue->assignee->id, 'name' => $issue->assignee->name],
            'sparkline' => $sparklines[$issue->id],
        ])->all());
    }

    /**
     * @return array<string, int>
     */
    private function statusCounts(Project $project): array
    {
        $counts = DB::table('issues')
            ->where('project_id', $project->id)
            ->groupBy('status')
            ->selectRaw('status, count(*) as aggregate')
            ->pluck('aggregate', 'status');

        $result = [];

        foreach (IssueStatus::cases() as $status) {
            $result[$status->value] = (int) ($counts[$status->value] ?? 0);
        }

        return $result;
    }

    /**
     * The assignee choices. Only the members page shows an email, and only to an admin.
     *
     * @return list<array{id: int, name: string}>
     */
    private function members(Project $project): array
    {
        return array_values(User::query()
            ->whereHas('organizations', fn ($query) => $query->whereKey($project->organization_id))
            ->orderBy('name')
            ->get(['id', 'name'])
            ->map(fn (User $user): array => ['id' => $user->id, 'name' => $user->name])
            ->all());
    }

    /**
     * The comments and the activity of the issue in one list, newest first.
     *
     * @return list<array<string, mixed>>
     */
    private function activity(Issue $issue): array
    {
        $comments = $issue->comments()->with('user:id,name')->latest('id')->limit(self::ACTIVITY_LIMIT)->get()
            ->map(fn (IssueComment $comment): array => [
                'key' => "comment-{$comment->id}",
                'type' => 'comment',
                'user' => $comment->user?->name,
                'body' => $comment->body,
                'data' => null,
                'created_at' => IssueDetail::time($comment->created_at),
            ]);

        $activity = $issue->activity()->with('user:id,name')->where('type', '!=', 'commented')->latest('id')->limit(self::ACTIVITY_LIMIT)->get()
            ->map(fn (IssueActivity $row): array => [
                'key' => "activity-{$row->id}",
                'type' => $row->type,
                'user' => $row->user?->name,
                'body' => null,
                'data' => $row->data,
                'created_at' => IssueDetail::time($row->created_at),
            ]);

        return $comments->concat($activity)
            ->sortByDesc('created_at')
            ->take(self::ACTIVITY_LIMIT)
            ->values()
            ->all();
    }
}
