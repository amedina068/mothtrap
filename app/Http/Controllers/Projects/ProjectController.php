<?php

namespace App\Http\Controllers\Projects;

use App\Actions\Projects\CreateProject;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Project;
use App\Queries\ProjectStats;
use App\Support\CurrentOrganization;
use App\Support\Platforms;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Route;
use Illuminate\Validation\Rule;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The project list of the organization, and the creation of a project.
 */
class ProjectController extends Controller
{
    use AuthorizesProjects;

    public function index(Request $request): Response
    {
        $organization = CurrentOrganization::for($request->user());

        if ($organization === null) {
            return Inertia::render('projects/Index', ['projects' => [], 'stats' => [], 'can' => ['create' => false]]);
        }

        $projects = $organization->projects()->orderBy('name')->get(['id', 'name', 'slug', 'platform']);
        $ids = array_values($projects->map(fn (Project $project): int => $project->id)->all());

        return Inertia::render('projects/Index', [
            'projects' => $projects->map(fn (Project $project): array => [
                'id' => $project->id,
                'name' => $project->name,
                'slug' => $project->slug,
                'platform' => $project->platform,
            ])->all(),
            // The counts come in a second request. If a count query fails,
            // the page shows the cards with an error and a retry button.
            'stats' => $ids === []
                ? []
                : Inertia::defer(fn (ProjectStats $stats): array => $stats->forProjects($ids), rescue: true),
            'can' => ['create' => Gate::allows('createProject', $organization)],
        ]);
    }

    public function create(Request $request): Response
    {
        $organization = CurrentOrganization::orFail($request->user());
        Gate::authorize('createProject', $organization);

        return Inertia::render('projects/Create', [
            'platforms' => Platforms::options(),
        ]);
    }

    public function store(Request $request, CreateProject $createProject): RedirectResponse
    {
        $organization = CurrentOrganization::orFail($request->user());
        Gate::authorize('createProject', $organization);

        $input = $request->validate([
            'name' => ['required', 'string', 'max:255'],
            'platform' => ['required', 'string', Rule::in(array_keys(Platforms::ALL))],
        ]);

        $project = $createProject->handle($organization, trim($input['name']), $input['platform']);

        Inertia::flash('toast', ['type' => 'success', 'message' => "Project {$project->name} created."]);

        // The first-run page shows the DSN and the SDK snippets.
        return Route::has('projects.first-event')
            ? redirect()->route('projects.first-event', $project)
            : redirect()->route('projects.keys.index', $project);
    }

    public function show(Request $request, Project $project): RedirectResponse
    {
        $this->ensureCanView($request, $project);

        return redirect()->route('projects.issues.index', $project);
    }
}
