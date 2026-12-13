<?php

namespace App\Http\Controllers\Projects;

use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Environment;
use App\Models\Project;
use App\Support\Platforms;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The settings of a project: the name, the platform, the retention, the
 * rate limit and the PII rules. The grouping version is read-only.
 *
 * `projects.scrub_rules` is a JSON array of key words. The ingest adds each
 * word to the sensitive key words of the default PII rules
 * (docs/event-model.md, "PII rules").
 */
class ProjectSettingsController extends Controller
{
    use AuthorizesProjects;

    public const MAX_SCRUB_RULES = 50;

    public function edit(Request $request, Project $project): Response
    {
        $this->ensureCanView($request, $project);

        return Inertia::render('projects/Settings', [
            'project' => [
                'id' => $project->id,
                'name' => $project->name,
                'slug' => $project->slug,
                'platform' => $project->platform,
                'event_retention_days' => $project->event_retention_days,
                'rate_limit_per_minute' => $project->rate_limit_per_minute,
                'scrub_defaults' => $project->scrub_defaults,
                'scrub_rules' => array_values($project->scrub_rules ?? []),
                'grouping_version' => $project->grouping_version,
            ],
            'platforms' => Platforms::options(),
            'environments' => $project->environments()->orderBy('name')->get(['id', 'name', 'is_hidden'])
                ->map(fn (Environment $environment): array => ['id' => $environment->id, 'name' => $environment->name, 'is_hidden' => $environment->is_hidden])
                ->all(),
            'can' => [
                'update' => Gate::allows('update', $project),
                'delete' => Gate::allows('delete', $project),
            ],
        ]);
    }

    public function update(Request $request, Project $project): RedirectResponse
    {
        $this->ensureCan($request, 'update', $project);

        $input = $request->validate([
            'name' => ['required', 'string', 'max:255'],
            'platform' => ['nullable', 'string', Rule::in(array_keys(Platforms::ALL))],
            'event_retention_days' => ['required', 'integer', 'min:1', 'max:3650'],
            'rate_limit_per_minute' => ['nullable', 'integer', 'min:1', 'max:1000000'],
            'scrub_defaults' => ['required', 'boolean'],
            'scrub_rules' => ['present', 'array', 'max:'.self::MAX_SCRUB_RULES],
            'scrub_rules.*' => ['required', 'string', 'max:64', 'regex:/^[A-Za-z0-9_.\-]+$/'],
        ], [
            'scrub_rules.*.regex' => 'A PII key word can have letters, numbers, "_", "-" and "." only.',
        ]);

        $rules = array_values(array_unique(array_map(fn (string $rule): string => strtolower(trim($rule)), $input['scrub_rules'])));

        $project->forceFill([
            'name' => trim($input['name']),
            'platform' => $input['platform'] ?? $project->platform,
            'event_retention_days' => $input['event_retention_days'],
            'rate_limit_per_minute' => $input['rate_limit_per_minute'],
            'scrub_defaults' => $input['scrub_defaults'],
            'scrub_rules' => $rules === [] ? null : $rules,
        ])->save();

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Project settings saved.']);

        return back();
    }

    /**
     * Hides an environment from the filters, or shows it again. The events
     * of a hidden environment stay.
     */
    public function environment(Request $request, Project $project, Environment $environment): RedirectResponse
    {
        $this->ensureCan($request, 'update', $project);

        $input = $request->validate(['is_hidden' => ['required', 'boolean']]);
        $environment->forceFill(['is_hidden' => $input['is_hidden']])->save();

        return back();
    }

    /**
     * Deletes the project with its keys, issues, events and alert rules.
     * The user types the project name to confirm.
     */
    public function destroy(Request $request, Project $project): RedirectResponse
    {
        $this->ensureCan($request, 'delete', $project);

        $request->validate([
            'confirm_name' => ['required', 'string', Rule::in([$project->name])],
        ], [
            'confirm_name.in' => 'Type the project name to delete the project.',
        ]);

        DB::transaction(function () use ($project): void {
            // The event tags and the events can be many rows. The foreign
            // keys also cascade, but explicit deletes keep SQLite fast.
            DB::table('event_tags')->where('project_id', $project->id)->delete();
            DB::table('events')->where('project_id', $project->id)->delete();
            DB::table('issue_hourly_counts')->where('project_id', $project->id)->delete();
            DB::table('issue_environments')->where('project_id', $project->id)->delete();
            DB::table('issue_releases')->where('project_id', $project->id)->delete();
            DB::table('issue_signals')->where('project_id', $project->id)->delete();
            $project->delete();
        });

        Inertia::flash('toast', ['type' => 'success', 'message' => "Project {$project->name} deleted."]);

        return redirect()->route('projects.index');
    }
}
