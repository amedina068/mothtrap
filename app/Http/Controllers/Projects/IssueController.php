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
use App\Queries\IssueSearch;
use App\Support\IssueCharts;
use App\Support\IssueDetail;
use App\Support\Page;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Arr;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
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

    /** The seconds that the issue list keeps a total for one set of filters. */
    public const TOTAL_TTL = 30;

    public function index(Request $request, Project $project): Response|RedirectResponse
    {
        $this->ensureCanView($request, $project);

        $filters = [
            'status' => (string) $request->query('status', 'unresolved'),
            'level' => $request->query('level'),
            'environment' => $request->query('environment'),
            'release' => $request->query('release'),
            'query' => $request->query('query'),
            'sort' => (string) $request->query('sort', 'last_seen'),
        ];

        try {
            // make() checks the filters and runs no query.
            $search = IssueSearch::make($project, $filters);
        } catch (ValidationException) {
            // A bad value in the URL shows the default list.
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
                'query' => is_string($filters['query']) ? $filters['query'] : '',
                'sort' => $filters['sort'],
            ],
            'issues' => fn (): array => $this->issueRows($search),
            'issues_total' => Inertia::defer(fn (): int => $this->total($project, $filters, $search), 'total'),
            'statusCounts' => Inertia::defer(fn (): array => $this->statusCounts($project), 'counts'),
            'filters_options' => Inertia::defer(fn (): array => $this->filterOptions($project, $filters), 'options'),
            'members' => Inertia::defer(fn (): array => $this->members($project), 'options'),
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
     * The count of the issues that match the filters. On Postgres with 1M
     * issues, a text search count took about 400 ms and a page of rows took
     * 2 ms. The list keeps the total for TOTAL_TTL seconds. The sort does
     * not change the total.
     *
     * @param  array<string, mixed>  $filters
     * @param  Builder<Issue>  $search
     */
    private function total(Project $project, array $filters, Builder $search): int
    {
        $key = 'project:'.$project->id.':issues:count:'.hash('xxh128', (string) json_encode(Arr::except($filters, 'sort')));

        return (int) Cache::remember($key, self::TOTAL_TTL, fn (): int => (clone $search)->count());
    }

    /**
     * The choices of the environment and the release filters. An active
     * value is always a choice, also a hidden environment or a release that
     * is older than the newest 50.
     *
     * @param  array<string, mixed>  $filters
     * @return array{environments: list<string>, releases: list<string>}
     */
    private function filterOptions(Project $project, array $filters): array
    {
        $environment = $filters['environment'];
        $release = $filters['release'];
        $environments = $project->environments()->where('is_hidden', false)->orderBy('name')->pluck('name')->all();
        $releases = $project->releases()->orderByDesc('id')->limit(50)->pluck('version')->all();

        if (is_string($environment) && $environment !== '' && ! in_array($environment, $environments, true)) {
            $environments[] = $environment;
            sort($environments);
        }

        if (is_string($release) && $release !== '' && ! in_array($release, $releases, true)) {
            $releases[] = $release;
        }

        return ['environments' => array_values($environments), 'releases' => array_values($releases)];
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
