<?php

namespace App\Http\Controllers\Api\V1;

use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Project;
use App\Support\Page;
use App\Support\ReleaseSummary;
use Dedoc\Scramble\Attributes\Group;
use Dedoc\Scramble\Attributes\QueryParameter;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;

#[Group('Releases', 'A release is a version of your app. rustybar adds a release when an event names a new version.', weight: 4)]
class ReleaseController extends Controller
{
    use AuthorizesProjects;

    /**
     * List releases.
     *
     * Returns the releases of a project, newest first, with the first and the
     * last stored event, the count of stored events and the count of new
     * issues. The list uses cursor pagination.
     */
    #[QueryParameter('per_page', 'From 1 to 100.', type: 'int', default: 25)]
    #[QueryParameter('cursor', 'The `meta.next_cursor` or `meta.prev_cursor` value of another page.', type: 'string')]
    public function index(Request $request, Project $project): JsonResponse
    {
        $this->ensureCanView($request, $project);

        $releases = Page::cursorPaginate($project->releases()->getQuery()->orderByDesc('id'), Page::perPage($request->query('per_page')), $request->query('cursor'));

        return response()->json(Page::fromCursor($releases, ReleaseSummary::for($project, collect($releases->items()))));
    }
}
