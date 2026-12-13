<?php

namespace App\Http\Controllers\Api\V1;

use App\Actions\Projects\CreateProject;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Project;
use App\Support\CurrentOrganization;
use App\Support\IssueDetail;
use App\Support\Page;
use App\Support\Platforms;
use App\Support\ServerTokens;
use Dedoc\Scramble\Attributes\Group;
use Dedoc\Scramble\Attributes\QueryParameter;
use Illuminate\Database\Eloquent\Collection;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;

#[Group('Projects', 'A project receives the errors of one app. Each project has a Sentry DSN and Rollbar access tokens.', weight: 1)]
class ProjectController extends Controller
{
    use AuthorizesProjects;

    /**
     * List projects.
     *
     * Returns the projects of each organization of the token user, by name.
     * The list uses cursor pagination.
     */
    #[QueryParameter('per_page', 'From 1 to 100.', type: 'int', default: 25)]
    #[QueryParameter('cursor', 'The `meta.next_cursor` or `meta.prev_cursor` value of another page.', type: 'string')]
    public function index(Request $request): JsonResponse
    {
        $projects = Page::cursorPaginate(
            Project::query()
                ->whereIn('organization_id', $request->user()->organizations()->select('organizations.id'))
                ->orderBy('name')
                ->orderBy('id'),
            Page::perPage($request->query('per_page')),
            $request->query('cursor'),
        );

        // Scramble needs an Eloquent collection here, or other list schemas of the OpenAPI document lose their item types.
        return response()->json(Page::fromCursor($projects, Collection::make($projects->items())->map(fn (Project $project): array => self::project($project))->all()));
    }

    /**
     * Get a project.
     *
     * Returns the project with the values that an SDK needs: the Sentry DSN,
     * and the Rollbar server token with two URLs. `rollbar.endpoint` is for
     * rollbar-php, rollbar-laravel and pyrollbar. `rollbar.item_url` is for
     * rollbar.js. Only an owner or an admin with a projects:write token gets
     * the server token. Other callers get a masked value, and
     * `rollbar.access_token_masked` is true.
     */
    public function show(Request $request, Project $project): JsonResponse
    {
        $this->ensureCanView($request, $project);

        return response()->json(['data' => self::project($project) + ['connection' => ServerTokens::connection($project, $request->user())]]);
    }

    /**
     * Create a project.
     *
     * Creates a project in the organization of the token user, with a Sentry
     * key, a Rollbar server token, a Rollbar browser token and a "New issues"
     * alert rule. Only an admin or an owner can create a project.
     */
    public function store(Request $request, CreateProject $createProject): JsonResponse
    {
        $organization = CurrentOrganization::orFail($request->user());
        Gate::forUser($request->user())->authorize('createProject', $organization);

        $input = $request->validate([
            'name' => ['required', 'string', 'max:255'],
            'platform' => ['nullable', 'string', Rule::in(array_keys(Platforms::ALL))],
        ]);

        $project = $createProject->handle($organization, trim($input['name']), $input['platform'] ?? null);

        return response()->json(['data' => self::project($project) + ['connection' => ServerTokens::connection($project, $request->user())]], 201);
    }

    /**
     * Update a project.
     *
     * Changes the name, the platform, the event retention or the rate limit.
     * Send only the fields to change. Only an admin or an owner can do this.
     */
    public function update(Request $request, Project $project): JsonResponse
    {
        $this->ensureCanView($request, $project);
        Gate::forUser($request->user())->authorize('update', $project);

        $input = $request->validate([
            'name' => ['sometimes', 'required', 'string', 'max:255'],
            'platform' => ['sometimes', 'nullable', 'string', Rule::in(array_keys(Platforms::ALL))],
            'event_retention_days' => ['sometimes', 'required', 'integer', 'min:1', 'max:3650'],
            'rate_limit_per_minute' => ['sometimes', 'nullable', 'integer', 'min:1', 'max:1000000'],
        ]);

        $project->forceFill($input)->save();

        return response()->json(['data' => self::project($project)]);
    }

    /**
     * @return array{id: int, organization_id: int, name: string, slug: string, platform: string|null, event_retention_days: int, rate_limit_per_minute: int|null, grouping_version: int, created_at: string|null}
     */
    public static function project(Project $project): array
    {
        return [
            'id' => $project->id,
            'organization_id' => $project->organization_id,
            'name' => $project->name,
            'slug' => $project->slug,
            'platform' => $project->platform,
            'event_retention_days' => (int) $project->event_retention_days,
            'rate_limit_per_minute' => $project->rate_limit_per_minute,
            'grouping_version' => (int) $project->grouping_version,
            'created_at' => IssueDetail::time($project->created_at),
        ];
    }
}
