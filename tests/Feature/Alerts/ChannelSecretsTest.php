<?php

namespace Tests\Feature\Alerts;

use App\Alerts\WebhookUrl;
use App\Models\NotificationChannel;
use App\Models\Organization;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The channel page never sends a stored webhook URL or signing secret to the
 * browser. The edit form gets {value: null, set: true} for each secret. A new
 * signing secret shows one time, in the flash of the save.
 */
class ChannelSecretsTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const SLACK_URL = 'https://hooks.slack.com/services/T01ABCDEFGH/B01ABCDEFGH/slack-token-123';

    private const DISCORD_URL = 'https://discord.com/api/webhooks/1/discord-token-456';

    private const WEBHOOK_URL = 'https://hooks.example.com/rustybar?token=hook-token-789';

    private const SIGNING_SECRET = 'whsec_signing-secret-000';

    protected function setUp(): void
    {
        parent::setUp();

        WebhookUrl::resolveUsing(fn (): string => '93.184.215.14');
    }

    protected function tearDown(): void
    {
        WebhookUrl::resolveUsing(null);

        parent::tearDown();
    }

    public function test_the_page_props_hold_no_stored_secret(): void
    {
        foreach ([Organization::ROLE_OWNER, Organization::ROLE_MEMBER] as $role) {
            [$user, , $organization] = $this->workspace($role);
            $this->channels($organization);

            $response = $this->actingAs($user)->get('/channels')->assertOk();
            $props = json_encode($response->inertiaProps(), JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES);

            foreach (['slack-token-123', 'discord-token-456', 'hook-token-789', self::SIGNING_SECRET] as $secret) {
                $this->assertStringNotContainsString($secret, $props, "The {$role} page holds a secret.");
            }
        }
    }

    public function test_the_edit_form_gets_a_set_flag_for_each_secret(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_ADMIN);
        $this->channels($organization);

        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page
            ->where('channels.0.editable', ['address' => ['value' => 'alerts@example.com', 'set' => true]])
            ->where('channels.1.editable', ['url' => ['value' => null, 'set' => true]])
            ->where('channels.2.editable', ['url' => ['value' => null, 'set' => true]])
            ->where('channels.3.editable', ['url' => ['value' => null, 'set' => true], 'secret' => ['value' => null, 'set' => true]])
            ->where('fields.slack.0.name', 'url')
            ->where('fields.slack.0.secret', true));
    }

    /**
     * The list target drops the last path segment, so no part of a token
     * shows. A fixed character cut shows the token when the ids are short.
     */
    public function test_the_target_hides_the_last_path_segment(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_MEMBER);
        $urls = [
            'slack' => 'https://hooks.slack.com/services/T0/B0/short-id-token',
            'discord' => 'https://discord.com/api/webhooks/1/short-id-token',
            'webhook' => 'https://hooks.example.com:8443/a/short-id-token/?token=query-token',
        ];

        foreach ($urls as $type => $url) {
            NotificationChannel::factory()->for($organization)->create(['name' => "Short {$type}", 'type' => $type, 'config' => ['url' => $url]]);
        }

        $this->channels($organization);

        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page
            ->where('channels.1.target', 'https://hooks.slack.com/services/T01ABCDEFGH/B01ABCDEFGH/…')
            ->where('channels.2.target', 'https://discord.com/api/webhooks/1/…')
            ->where('channels.3.target', 'https://hooks.example.com/…')
            ->where('channels.4.target', 'https://discord.com/api/webhooks/1/…')
            ->where('channels.5.target', 'https://hooks.slack.com/services/T0/B0/…')
            ->where('channels.6.target', 'https://hooks.example.com:8443/a/…'));

        $props = json_encode($this->actingAs($user)->get('/channels')->inertiaProps(), JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES);
        $this->assertStringNotContainsString('short', $props);
        $this->assertStringNotContainsString('query-token', $props);
    }

    public function test_a_member_gets_no_editable_values(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_MEMBER);
        $this->channels($organization);

        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page
            ->where('channels.0.editable', null)
            ->where('channels.3.editable', null));
    }

    public function test_an_empty_url_on_update_keeps_the_stored_url(): void
    {
        [$user, , $organization] = $this->workspace();
        [, $slack, , $webhook] = $this->channels($organization);

        $this->actingAs($user)->patch("/channels/{$slack->id}", ['name' => 'Renamed', 'url' => ''])->assertSessionHasNoErrors();
        $this->actingAs($user)->patch("/channels/{$webhook->id}", ['name' => 'Renamed'])->assertSessionHasNoErrors();

        $this->assertSame(['url' => self::SLACK_URL], $slack->fresh()->config);
        $this->assertSame(['url' => self::WEBHOOK_URL, 'secret' => self::SIGNING_SECRET], $webhook->fresh()->config);
    }

    public function test_a_new_signing_secret_shows_one_time_in_the_flash(): void
    {
        [$user, , $organization] = $this->workspace();

        $created = $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'Hook', 'url' => 'https://hooks.example.com/a']);
        $webhook = $organization->notificationChannels()->sole();
        $created->assertInertiaFlash('channel_secret', $webhook->config['secret']);

        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page->hasFlash('channel_secret', $webhook->config['secret']));
        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page->missingFlash('channel_secret'));

        $this->actingAs($user)->patch("/channels/{$webhook->id}", ['name' => 'Hook'])->assertInertiaFlashMissing('channel_secret');
        $this->actingAs($user)->patch("/channels/{$webhook->id}", ['name' => 'Hook', 'rotate_secret' => true])
            ->assertInertiaFlash('channel_secret', $webhook->fresh()->config['secret']);
    }

    /**
     * @return list<NotificationChannel>
     */
    private function channels(Organization $organization): array
    {
        return [
            NotificationChannel::factory()->for($organization)->create(['name' => 'A email', 'config' => ['address' => 'alerts@example.com']]),
            NotificationChannel::factory()->for($organization)->create(['name' => 'B slack', 'type' => 'slack', 'config' => ['url' => self::SLACK_URL]]),
            NotificationChannel::factory()->for($organization)->create(['name' => 'C discord', 'type' => 'discord', 'config' => ['url' => self::DISCORD_URL]]),
            NotificationChannel::factory()->for($organization)->create(['name' => 'D hook', 'type' => 'webhook', 'config' => ['url' => self::WEBHOOK_URL, 'secret' => self::SIGNING_SECRET]]),
        ];
    }
}
