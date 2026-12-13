<?php

namespace App\Http\Controllers\Projects;

use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Project;
use App\Support\Page;
use App\Support\ReleaseSummary;
use Illuminate\Http\Request;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The releases of a project with the first event, the last event and the
 * new issues of each release.
 */
class ReleaseController extends Controller
{
    use AuthorizesProjects;

    public const PER_PAGE = 25;

    public function index(Request $request, Project $project): Response
    {
        $this->ensureCanView($request, $project);

        $releases = $project->releases()->orderByDesc('id')->paginate(self::PER_PAGE);

        return Inertia::render('releases/Index', [
            'project' => ['id' => $project->id, 'name' => $project->name],
            'releases' => Page::fromOffset($releases, ReleaseSummary::for($project, $releases->getCollection())),
        ]);
    }
}
