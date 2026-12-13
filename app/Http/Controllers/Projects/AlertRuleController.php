<?php

namespace App\Http\Controllers\Projects;

use App\Enums\Level;
use App\Enums\SignalKind;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\AlertRule;
use App\Models\NotificationChannel;
use App\Models\Project;
use App\Support\IssueDetail;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Illuminate\Validation\Rule;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The alert rules of a project. A rule sends to the notification channels
 * of the organization.
 */
class AlertRuleController extends Controller
{
    use AuthorizesProjects;

    public function index(Request $request, Project $project): Response
    {
        $this->ensureCanView($request, $project);

        return Inertia::render('alerts/Index', [
            'project' => ['id' => $project->id, 'name' => $project->name],
            'rules' => $project->alertRules()->with('channels:id')->orderBy('name')->get()->map(fn (AlertRule $rule): array => [
                'id' => $rule->id,
                'name' => $rule->name,
                'trigger' => $rule->trigger->value,
                'threshold_count' => $rule->threshold_count,
                'threshold_window_minutes' => $rule->threshold_window_minutes,
                'environment' => $rule->environment,
                'min_level' => $rule->min_level?->value,
                'cooldown_minutes' => $rule->cooldown_minutes,
                'is_active' => $rule->is_active,
                'last_fired_at' => IssueDetail::time($rule->last_fired_at),
                'channel_ids' => $rule->channels->modelKeys(),
            ])->all(),
            'channels' => $project->organization->notificationChannels()->orderBy('name')->get(['id', 'name', 'type', 'is_active'])
                ->map(fn (NotificationChannel $channel): array => [
                    'id' => $channel->id,
                    'name' => $channel->name,
                    'type' => $channel->type,
                    'is_active' => $channel->is_active,
                ])->all(),
            'environments' => $project->environments()->where('is_hidden', false)->orderBy('name')->pluck('name')->all(),
            'levels' => array_column(Level::cases(), 'value'),
            'triggers' => array_column(SignalKind::cases(), 'value'),
            'can' => ['manage' => Gate::allows('manageAlerts', $project)],
        ]);
    }

    public function store(Request $request, Project $project): RedirectResponse
    {
        $this->ensureCan($request, 'manageAlerts', $project);
        $input = $this->validated($request, $project);

        DB::transaction(function () use ($project, $input): void {
            $rule = $project->alertRules()->create($this->attributes($input));
            $rule->channels()->sync($input['channel_ids']);
        });

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Alert rule created.']);

        return back();
    }

    public function update(Request $request, Project $project, AlertRule $alertRule): RedirectResponse
    {
        $this->ensureCan($request, 'manageAlerts', $project);

        if ($request->has('is_active') && count($request->except(['_method'])) === 1) {
            $alertRule->forceFill(['is_active' => $request->boolean('is_active')])->save();

            return back();
        }

        $input = $this->validated($request, $project);

        DB::transaction(function () use ($alertRule, $input): void {
            $alertRule->forceFill($this->attributes($input))->save();
            $alertRule->channels()->sync($input['channel_ids']);
        });

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Alert rule saved.']);

        return back();
    }

    public function destroy(Request $request, Project $project, AlertRule $alertRule): RedirectResponse
    {
        $this->ensureCan($request, 'manageAlerts', $project);

        $alertRule->delete();

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Alert rule deleted.']);

        return back();
    }

    /**
     * @return array<string, mixed>
     */
    private function validated(Request $request, Project $project): array
    {
        $threshold = $request->input('trigger') === SignalKind::Threshold->value;

        return $request->validate([
            'name' => ['required', 'string', 'max:255'],
            'trigger' => ['required', Rule::enum(SignalKind::class)],
            'threshold_count' => [Rule::requiredIf($threshold), 'nullable', 'integer', 'min:1', 'max:10000000'],
            'threshold_window_minutes' => [Rule::requiredIf($threshold), 'nullable', 'integer', 'min:1', 'max:10080'],
            'environment' => ['nullable', 'string', 'max:64'],
            'min_level' => ['nullable', Rule::enum(Level::class)],
            'cooldown_minutes' => ['required', 'integer', 'min:0', 'max:10080'],
            'is_active' => ['sometimes', 'boolean'],
            'channel_ids' => ['present', 'array'],
            'channel_ids.*' => ['integer', Rule::exists('notification_channels', 'id')->where('organization_id', $project->organization_id)],
        ]);
    }

    /**
     * @param  array<string, mixed>  $input
     * @return array<string, mixed>
     */
    private function attributes(array $input): array
    {
        $threshold = $input['trigger'] === SignalKind::Threshold->value;

        return [
            'name' => trim($input['name']),
            'trigger' => $input['trigger'],
            'threshold_count' => $threshold ? $input['threshold_count'] : null,
            'threshold_window_minutes' => $threshold ? $input['threshold_window_minutes'] : null,
            'environment' => ($input['environment'] ?? null) ?: null,
            'min_level' => ($input['min_level'] ?? null) ?: null,
            'cooldown_minutes' => $input['cooldown_minutes'],
            'is_active' => $input['is_active'] ?? true,
        ];
    }
}
