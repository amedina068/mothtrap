<?php

namespace App\Http\Controllers\Projects;

use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Support\IssueDetail;
use App\Support\ServerTokens;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The client keys of a project: the Sentry DSN keys and the Rollbar access
 * tokens. The ingest reloads the keys within 5 seconds of a change.
 *
 * The page always masks a post_server_item token, also for an owner. The
 * full value shows one time, in the `server_token` flash of the create,
 * rotate or reveal action.
 */
class ProjectKeyController extends Controller
{
    use AuthorizesProjects;

    public function index(Request $request, Project $project): Response
    {
        $this->ensureCanView($request, $project);

        return Inertia::render('projects/Keys', [
            'project' => ['id' => $project->id, 'name' => $project->name],
            'keys' => $project->keys()->orderBy('kind')->orderBy('id')->get()->map(fn (ProjectKey $key): array => [
                'id' => $key->id,
                'name' => $key->name,
                'kind' => $key->kind,
                'public_key' => ServerTokens::hides($key, visible: false) ? (string) ServerTokens::mask($key->public_key) : $key->public_key,
                'masked' => ServerTokens::hides($key, visible: false),
                'scope' => $key->scope,
                'is_active' => $key->is_active,
                'rate_limit_per_minute' => $key->rate_limit_per_minute,
                'last_used_at' => IssueDetail::time($key->last_used_at),
                'created_at' => IssueDetail::time($key->created_at),
                'dsn' => $key->dsn(),
            ])->all(),
            'rollbar' => Project::rollbarUrls(),
            'scopes' => [ProjectKey::SCOPE_POST_SERVER_ITEM, ProjectKey::SCOPE_POST_CLIENT_ITEM],
            'can' => ['manage' => Gate::allows('manageKeys', $project)],
        ]);
    }

    public function store(Request $request, Project $project): RedirectResponse
    {
        $this->ensureCan($request, 'manageKeys', $project);

        $input = $request->validate([
            'name' => ['required', 'string', 'max:100'],
            'kind' => ['required', Rule::in([ProjectKey::KIND_SENTRY, ProjectKey::KIND_ROLLBAR])],
            'scope' => ['nullable', 'required_if:kind,'.ProjectKey::KIND_ROLLBAR, Rule::in([ProjectKey::SCOPE_POST_SERVER_ITEM, ProjectKey::SCOPE_POST_CLIENT_ITEM])],
            'rate_limit_per_minute' => ['nullable', 'integer', 'min:1', 'max:1000000'],
        ]);

        $key = $project->keys()->create([
            'name' => trim($input['name']),
            'kind' => $input['kind'],
            'public_key' => ProjectKey::newPublicKey(),
            'scope' => $input['kind'] === ProjectKey::KIND_ROLLBAR ? $input['scope'] : null,
            'rate_limit_per_minute' => $input['rate_limit_per_minute'] ?? null,
        ]);

        $this->flashServerToken($key);
        Inertia::flash('toast', ['type' => 'success', 'message' => 'Key created.']);

        return back();
    }

    /**
     * Changes the name, the rate limit, or turns the key on or off.
     */
    public function update(Request $request, Project $project, ProjectKey $key): RedirectResponse
    {
        $this->ensureCan($request, 'manageKeys', $project);

        $input = $request->validate([
            'name' => ['sometimes', 'required', 'string', 'max:100'],
            'is_active' => ['sometimes', 'required', 'boolean'],
            'rate_limit_per_minute' => ['sometimes', 'nullable', 'integer', 'min:1', 'max:1000000'],
        ]);

        $key->fill($input)->save();

        Inertia::flash('toast', ['type' => 'success', 'message' => match (true) {
            array_key_exists('is_active', $input) && ! $input['is_active'] => 'Key disabled. The ingest refuses it within 5 seconds.',
            array_key_exists('is_active', $input) => 'Key enabled.',
            default => 'Key saved.',
        }]);

        return back();
    }

    /**
     * Gives the key a new value. The old value stops working within 5
     * seconds, so each SDK must get the new DSN or token.
     */
    public function rotate(Request $request, Project $project, ProjectKey $key): RedirectResponse
    {
        $this->ensureCan($request, 'manageKeys', $project);

        $key->forceFill(['public_key' => ProjectKey::newPublicKey()])->save();
        $this->flashServerToken($key);

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Key rotated. Update the SDKs that use the old value.']);

        return back();
    }

    /**
     * Shows the existing server token one time, with no rotate. The route
     * needs a recent password confirmation.
     */
    public function reveal(Request $request, Project $project, ProjectKey $key): RedirectResponse
    {
        $this->ensureCan($request, 'manageKeys', $project);
        abort_unless(ServerTokens::hides($key, visible: false), 404);

        $this->flashServerToken($key);

        return back();
    }

    /**
     * Shows a new server token one time. The DSN and a browser token show on
     * the page, so they need no flash.
     */
    private function flashServerToken(ProjectKey $key): void
    {
        if (ServerTokens::hides($key, visible: false)) {
            Inertia::flash('server_token', ['id' => $key->id, 'name' => $key->name, 'value' => $key->public_key]);
        }
    }
}
