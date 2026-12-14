<?php

namespace Tests\Feature\Models;

use App\Enums\IssueStatus;
use App\Enums\Level;
use App\Enums\SignalKind;
use App\Models\AlertRule;
use App\Models\Environment;
use App\Models\Event;
use App\Models\EventTag;
use App\Models\Issue;
use App\Models\IssueActivity;
use App\Models\IssueComment;
use App\Models\IssueHourlyCount;
use App\Models\IssueSignal;
use App\Models\NotificationChannel;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\Release;
use App\Models\Team;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Tests\TestCase;

/**
 * The models of the tables in docs/schema.md. The suite runs on SQLite and on
 * Postgres 17, so these tests also prove the casts on both databases.
 */
class ContractModelsTest extends TestCase
{
    use RefreshDatabase;

    public function test_the_event_factory_writes_a_fixture_that_the_model_reads(): void
    {
        $event = Event::factory()->fixture('php-laravel-queue-job')->create();
        $fixture = json_decode((string) file_get_contents(base_path('tests/fixtures/events/php-laravel-queue-job.json')), true);

        $fresh = Event::query()->findOrFail($event->id);

        $this->assertSame($fixture['event_id'], $fresh->event_id);
        $this->assertSame($fixture, $fresh->payload);
        $this->assertSame(strlen(json_encode($fixture, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE)), $fresh->payload_size);
        $this->assertSame(Level::Error, $fresh->level);
        $this->assertSame('production', $fresh->environment);
        $this->assertSame('2026.12.1', $fresh->release);
        $this->assertSame('42', $fresh->user_id);
        $this->assertSame('2026-12-11 10:00:00', $fresh->occurred_at?->format('Y-m-d H:i:s'));
        $this->assertTrue($fresh->issue->is($event->issue));
        $this->assertTrue($fresh->project->is($event->issue->project));
    }

    public function test_the_payload_column_holds_gzip_bytes(): void
    {
        $event = Event::factory()->create();

        $raw = DB::table('events')->where('id', $event->id)->value('payload');
        $raw = is_resource($raw) ? stream_get_contents($raw) : $raw;

        $this->assertSame("\x1f\x8b", substr((string) $raw, 0, 2));
    }

    public function test_an_issue_reads_its_rows(): void
    {
        $issue = Issue::factory()->create();
        $event = Event::factory()->for($issue)->create();
        EventTag::factory()->for($event)->create(['key' => 'browser', 'value' => 'Firefox']);
        IssueHourlyCount::factory()->for($issue)->create(['hour' => '2026-12-11 10:00:00', 'count' => 3]);
        IssueSignal::factory()->for($issue)->create(['kind' => SignalKind::NewIssue]);
        IssueComment::factory()->for($issue)->create();
        IssueActivity::factory()->for($issue)->create(['type' => 'resolved', 'data' => ['release' => '1.0.0']]);

        $issue->refresh();

        $this->assertSame([$event->id], $issue->events->pluck('id')->all());
        $this->assertSame(['browser' => 'Firefox'], $issue->tags->pluck('value', 'key')->all());
        $this->assertSame($issue->project_id, $issue->tags->first()->project_id);
        $this->assertSame(3, $issue->hourlyCounts->first()->count);
        $this->assertSame(SignalKind::NewIssue, $issue->signals->first()->kind);
        $this->assertCount(1, $issue->comments);
        $this->assertSame(['release' => '1.0.0'], $issue->activity->first()->data);
        $this->assertTrue($issue->project->issues->first()->is($issue));
    }

    public function test_the_issue_casts_its_state_columns(): void
    {
        $user = User::factory()->create();
        $issue = Issue::factory()->resolved()->create(['assigned_user_id' => $user->id]);

        $fresh = Issue::query()->findOrFail($issue->id);

        $this->assertSame(IssueStatus::Resolved, $fresh->status);
        $this->assertSame(Level::Error, $fresh->level);
        $this->assertFalse($fresh->is_regression);
        $this->assertNotNull($fresh->resolved_at);
        $this->assertTrue($fresh->assignee->is($user));
        $this->assertIsInt($fresh->times_seen);
    }

    public function test_the_enums_have_the_values_of_the_schema(): void
    {
        $this->assertSame(['unresolved', 'resolved', 'muted'], array_column(IssueStatus::cases(), 'value'));
        $this->assertSame(['fatal', 'error', 'warning', 'info', 'debug'], array_column(Level::cases(), 'value'));
        $this->assertSame(['new_issue', 'regression', 'threshold'], array_column(SignalKind::cases(), 'value'));
    }

    public function test_a_project_reads_its_rows(): void
    {
        $team = Team::factory()->create();
        $project = Project::factory()->for($team->organization)->create(['team_id' => $team->id]);
        ProjectKey::factory()->for($project)->create();
        ProjectKey::factory()->for($project)->rollbar()->create();
        Release::factory()->for($project)->create(['version' => '1.2.0']);
        Environment::factory()->for($project)->create(['name' => 'staging']);
        AlertRule::factory()->for($project)->threshold(100, 60)->create();

        $project->refresh();

        $this->assertTrue($project->team->is($team));
        $this->assertSame(['rollbar', 'sentry'], $project->keys->pluck('kind')->sort()->values()->all());
        $this->assertSame(['1.2.0'], $project->releases->pluck('version')->all());
        $this->assertSame(['staging'], $project->environments->pluck('name')->all());
        $this->assertFalse($project->environments->first()->is_hidden);
        $this->assertSame(SignalKind::Threshold, $project->alertRules->first()->trigger);
        $this->assertSame(100, $project->alertRules->first()->threshold_count);
        $this->assertTrue($team->organization->teams->first()->is($team));
    }

    public function test_a_project_names_its_visible_environments(): void
    {
        $project = Project::factory()->create();
        Environment::factory()->for($project)->create(['name' => 'staging']);
        Environment::factory()->for($project)->create(['name' => 'production']);
        Environment::factory()->for($project)->create(['name' => 'ci', 'is_hidden' => true]);
        Environment::factory()->create(['name' => 'other-project']);

        $this->assertSame(['production', 'staging'], $project->visibleEnvironmentNames());
    }

    public function test_an_alert_rule_sends_to_its_channels_and_the_config_is_encrypted(): void
    {
        $rule = AlertRule::factory()->create();
        $channel = NotificationChannel::factory()->create([
            'organization_id' => $rule->project->organization_id,
            'type' => 'slack',
            'config' => ['webhook_url' => 'https://hooks.slack.com/services/T000/B000/XXXX'],
        ]);
        $rule->channels()->attach($channel);

        $stored = (string) DB::table('notification_channels')->where('id', $channel->id)->value('config');

        $this->assertStringNotContainsString('hooks.slack.com', $stored);
        $this->assertSame('https://hooks.slack.com/services/T000/B000/XXXX', $rule->channels->first()->config['webhook_url']);
        $this->assertTrue($channel->alertRules->first()->is($rule));
        $this->assertTrue($channel->organization->notificationChannels->first()->is($channel));
    }

    public function test_team_members_and_signal_columns(): void
    {
        $team = Team::factory()->create();
        $user = User::factory()->create();
        $team->users()->attach($user);
        $rule = AlertRule::factory()->threshold(10, 5)->create();
        $issue = Issue::factory()->for($rule->project)->create();
        $signal = IssueSignal::factory()->for($issue)->create([
            'kind' => SignalKind::Threshold,
            'alert_rule_id' => $rule->id,
            'data' => ['count' => 12, 'window_minutes' => 5],
        ]);

        $fresh = IssueSignal::query()->findOrFail($signal->id);

        $this->assertTrue($user->teams->first()->is($team));
        $this->assertSame(['count' => 12, 'window_minutes' => 5], $fresh->data);
        $this->assertTrue($fresh->alertRule->is($rule));
        $this->assertNull($fresh->processed_at);
        $this->assertSame(0, $fresh->attempts);
        $this->assertSame($issue->project_id, $fresh->project_id);
        $this->assertInstanceOf(Organization::class, $fresh->project->organization);
    }
}
