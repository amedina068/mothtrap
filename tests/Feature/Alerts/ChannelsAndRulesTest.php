<?php

namespace Tests\Feature\Alerts;

use App\Alerts\WebhookSignature;
use App\Alerts\WebhookUrl;
use App\Mail\AlertMail;
use App\Models\AlertRule;
use App\Models\NotificationChannel;
use App\Models\Organization;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Http\Client\Request;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Mail;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

class ChannelsAndRulesTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    protected function setUp(): void
    {
        parent::setUp();

        Http::preventStrayRequests();
        WebhookUrl::resolveUsing(fn (string $host): string => $host === 'internal.example.com' ? '169.254.169.254' : '93.184.215.14');
    }

    protected function tearDown(): void
    {
        WebhookUrl::resolveUsing(null);

        parent::tearDown();
    }

    public function test_an_admin_adds_each_channel_type(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_ADMIN);

        $this->actingAs($user)->post('/channels', ['type' => 'email', 'name' => 'On call', 'address' => 'Oncall@Example.com'])->assertSessionHasNoErrors();
        $this->actingAs($user)->post('/channels', ['type' => 'slack', 'name' => 'Slack', 'url' => 'https://hooks.slack.com/services/T0/B0/x'])->assertSessionHasNoErrors();
        $this->actingAs($user)->post('/channels', ['type' => 'discord', 'name' => 'Discord', 'url' => 'https://discord.com/api/webhooks/1/abc'])->assertSessionHasNoErrors();
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'Hook', 'url' => 'https://hooks.example.com/rustybar'])->assertSessionHasNoErrors();

        $channels = $organization->notificationChannels()->orderBy('id')->get();
        $this->assertSame(['email', 'slack', 'discord', 'webhook'], $channels->pluck('type')->all());
        $this->assertSame(['address' => 'oncall@example.com'], $channels[0]->config);
        $this->assertStringStartsWith('whsec_', $channels[3]->config['secret']);

        $this->actingAs($user)->get('/channels')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('channels/Index')
                ->has('channels', 4)
                ->where('channels.1.editable.secret', ['value' => null, 'set' => true])
                ->where('can.manage', true));
    }

    public function test_the_urls_are_checked(): void
    {
        [$user] = $this->workspace();

        $this->actingAs($user)->post('/channels', ['type' => 'slack', 'name' => 'S', 'url' => 'https://example.com/hook'])->assertSessionHasErrors('url');
        $this->actingAs($user)->post('/channels', ['type' => 'discord', 'name' => 'D', 'url' => 'https://hooks.slack.com/x'])->assertSessionHasErrors('url');
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'http://127.0.0.1:8080/hook'])->assertSessionHasErrors('url');
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'https://internal.example.com/x'])->assertSessionHasErrors('url');
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'ftp://example.com/x'])->assertSessionHasErrors('url');
        $this->actingAs($user)->post('/channels', ['type' => 'email', 'name' => 'E', 'address' => 'not-an-email'])->assertSessionHasErrors('address');
        $this->actingAs($user)->post('/channels', ['type' => 'pager', 'name' => 'P'])->assertSessionHasErrors('type');

        // A private network needs the opt-in RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS=true.
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'http://10.0.0.5/hook'])->assertSessionHasErrors('url');
        config(['rustybar.webhooks.allow_private' => true]);
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'http://10.0.0.5/hook'])->assertSessionHasNoErrors();
    }

    public function test_a_member_reads_the_channels_but_cannot_change_them(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_MEMBER);
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => 'webhook', 'config' => ['url' => 'https://hooks.example.com/x', 'secret' => 'whsec_1']]);

        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page
            ->where('can.manage', false)
            ->where('channels.0.editable', null)
            ->missing('channels.0.config'));
        $this->actingAs($user)->post('/channels', ['type' => 'email', 'name' => 'E', 'address' => 'a@example.com'])->assertForbidden();
        $this->actingAs($user)->post("/channels/{$channel->id}/test")->assertForbidden();
    }

    public function test_update_rotate_and_delete_a_channel(): void
    {
        [$user, , $organization] = $this->workspace();
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => 'webhook', 'config' => ['url' => 'https://hooks.example.com/a', 'secret' => 'whsec_old']]);

        $this->actingAs($user)->patch("/channels/{$channel->id}", ['name' => 'Renamed', 'url' => 'https://hooks.example.com/b', 'is_active' => false])->assertSessionHasNoErrors();
        $channel->refresh();
        $this->assertSame('Renamed', $channel->name);
        $this->assertSame('whsec_old', $channel->config['secret']);
        $this->assertFalse($channel->is_active);

        $this->actingAs($user)->patch("/channels/{$channel->id}", ['name' => 'Renamed', 'url' => 'https://hooks.example.com/b', 'rotate_secret' => true]);
        $this->assertNotSame('whsec_old', $channel->fresh()->config['secret']);

        $other = NotificationChannel::factory()->create();
        $this->actingAs($user)->delete("/channels/{$other->id}")->assertNotFound();
        $this->actingAs($user)->delete("/channels/{$channel->id}")->assertRedirect();
        $this->assertModelMissing($channel);
    }

    public function test_the_test_button_sends_each_type(): void
    {
        [$user, , $organization] = $this->workspace();
        config(['mail.default' => 'smtp']);
        Mail::fake();
        Http::fake(['*' => Http::response('ok')]);

        $email = NotificationChannel::factory()->for($organization)->create(['config' => ['address' => 'alerts@example.com']]);
        $slack = NotificationChannel::factory()->for($organization)->create(['type' => 'slack', 'config' => ['url' => 'https://hooks.slack.com/services/x']]);
        $discord = NotificationChannel::factory()->for($organization)->create(['type' => 'discord', 'config' => ['url' => 'https://discord.com/api/webhooks/1/x']]);
        $webhook = NotificationChannel::factory()->for($organization)->create(['type' => 'webhook', 'config' => ['url' => 'https://hooks.example.com/r', 'secret' => 'whsec_test']]);

        foreach ([$email, $slack, $discord, $webhook] as $channel) {
            $this->actingAs($user)->post("/channels/{$channel->id}/test")
                ->assertRedirect()
                ->assertInertiaFlash('toast.type', 'success');
        }

        Mail::assertSent(AlertMail::class, fn (AlertMail $mail) => $mail->hasTo('alerts@example.com'));
        Http::assertSent(fn (Request $request) => $request->url() === 'https://hooks.slack.com/services/x' && str_contains($request['text'], 'Test notification'));
        Http::assertSent(fn (Request $request) => $request->url() === 'https://discord.com/api/webhooks/1/x' && $request['content'] === 'Test notification from rustybar');
        Http::assertSent(function (Request $request): bool {
            if ($request->url() !== 'https://hooks.example.com/r') {
                return false;
            }

            return $request->header('X-Rustybar-Event')[0] === 'test'
                && WebhookSignature::verify($request->header('X-Rustybar-Signature')[0], $request->header('X-Rustybar-Timestamp')[0], $request->body(), 'whsec_test');
        });
    }

    public function test_a_failed_test_shows_the_error_and_keeps_it_on_the_channel(): void
    {
        [$user, , $organization] = $this->workspace();
        Http::fake(['*' => Http::response('no', 404)]);
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => 'slack', 'config' => ['url' => 'https://hooks.slack.com/services/x']]);

        $this->actingAs($user)->post("/channels/{$channel->id}/test")->assertInertiaFlash('toast.type', 'error');

        $this->assertNotNull($channel->fresh()->last_error);
        $this->assertNotNull($channel->fresh()->last_error_at);
    }

    public function test_the_alert_rules_page_and_crud(): void
    {
        [$user, $project, $organization] = $this->workspace(Organization::ROLE_ADMIN);
        $channel = NotificationChannel::factory()->for($organization)->create();
        $foreignChannel = NotificationChannel::factory()->create();
        $project->environments()->forceCreate(['name' => 'production']);

        $this->actingAs($user)->get("/projects/{$project->id}/alerts")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('alerts/Index')
                ->where('channels.0.id', $channel->id)
                ->where('environments', ['production'])
                ->where('triggers', ['new_issue', 'regression', 'threshold']));

        $this->actingAs($user)->post("/projects/{$project->id}/alerts", [
            'name' => 'Spikes',
            'trigger' => 'threshold',
            'threshold_count' => 100,
            'threshold_window_minutes' => 10,
            'environment' => 'production',
            'min_level' => 'error',
            'cooldown_minutes' => 30,
            'channel_ids' => [$channel->id],
        ])->assertSessionHasNoErrors();

        $rule = AlertRule::query()->sole();
        $this->assertSame('threshold', $rule->trigger->value);
        $this->assertSame('error', $rule->min_level->value);
        $this->assertSame([$channel->id], $rule->channels()->pluck('notification_channels.id')->all());

        $this->actingAs($user)->post("/projects/{$project->id}/alerts", ['name' => 'X', 'trigger' => 'threshold', 'cooldown_minutes' => 60, 'channel_ids' => []])
            ->assertSessionHasErrors(['threshold_count', 'threshold_window_minutes']);
        $this->actingAs($user)->post("/projects/{$project->id}/alerts", ['name' => 'X', 'trigger' => 'new_issue', 'cooldown_minutes' => 60, 'channel_ids' => [$foreignChannel->id]])
            ->assertSessionHasErrors('channel_ids.0');

        $this->actingAs($user)->patch("/projects/{$project->id}/alerts/{$rule->id}", [
            'name' => 'New issues', 'trigger' => 'new_issue', 'cooldown_minutes' => 60, 'channel_ids' => [],
        ])->assertSessionHasNoErrors();
        $rule->refresh();
        $this->assertSame('new_issue', $rule->trigger->value);
        $this->assertNull($rule->threshold_count);
        $this->assertSame(0, $rule->channels()->count());

        $this->actingAs($user)->patch("/projects/{$project->id}/alerts/{$rule->id}", ['is_active' => false])->assertRedirect();
        $this->assertFalse($rule->fresh()->is_active);

        $this->actingAs($user)->delete("/projects/{$project->id}/alerts/{$rule->id}")->assertRedirect();
        $this->assertModelMissing($rule);
    }

    public function test_the_rule_environment_choices_leave_out_hidden_environments(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_ADMIN);
        $project->environments()->forceCreate(['name' => 'staging']);
        $project->environments()->forceCreate(['name' => 'production']);
        $project->environments()->forceCreate(['name' => 'ci', 'is_hidden' => true]);

        $this->actingAs($user)->get("/projects/{$project->id}/alerts")
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page->where('environments', ['production', 'staging']));
    }

    public function test_a_member_cannot_change_alert_rules(): void
    {
        [$user, $project] = $this->workspace(Organization::ROLE_MEMBER);

        $this->actingAs($user)->get("/projects/{$project->id}/alerts")->assertOk()->assertInertia(fn (Assert $page) => $page->where('can.manage', false));
        $this->actingAs($user)->post("/projects/{$project->id}/alerts", ['name' => 'X', 'trigger' => 'new_issue', 'cooldown_minutes' => 60, 'channel_ids' => []])->assertForbidden();
    }
}
