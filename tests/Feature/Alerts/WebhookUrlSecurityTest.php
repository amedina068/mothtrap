<?php

namespace Tests\Feature\Alerts;

use App\Alerts\AlertMessage;
use App\Alerts\ChannelSenders;
use App\Alerts\WebhookUrl;
use App\Models\NotificationChannel;
use App\Models\Organization;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Http\Client\ConnectionException;
use Illuminate\Http\Client\Request;
use Illuminate\Support\Facades\Http;
use PHPUnit\Framework\Attributes\DataProvider;
use RuntimeException;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;
use Throwable;

/**
 * The SSRF checks of the Slack, Discord and webhook channels: both address
 * families, the private networks, the pinned connection and the error text.
 */
class WebhookUrlSecurityTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    /** @var array<string, list<string>> */
    private array $dns = [];

    protected function setUp(): void
    {
        parent::setUp();

        Http::preventStrayRequests();
        $this->dns = [
            'hooks.example.com' => ['93.184.215.14'],
            'hooks.slack.com' => ['54.230.1.1'],
            'discord.com' => ['162.159.128.233'],
        ];
        WebhookUrl::resolveUsing(fn (string $host): array => $this->dns[$host] ?? []);
    }

    protected function tearDown(): void
    {
        WebhookUrl::resolveUsing(null);

        parent::tearDown();
    }

    /**
     * @return array<string, array{string}>
     */
    public static function blockedAddresses(): array
    {
        return [
            'IPv4 loopback' => ['127.0.0.1'],
            'IPv4 loopback range' => ['127.1.2.3'],
            'this network' => ['0.0.0.0'],
            'this network range' => ['0.1.2.3'],
            'link-local and the metadata service' => ['169.254.169.254'],
            'private 10/8' => ['10.0.0.5'],
            'private 172.16/12' => ['172.20.1.1'],
            'private 192.168/16' => ['192.168.1.10'],
            'CGNAT and the Alibaba metadata service' => ['100.100.100.200'],
            'the Oracle metadata service' => ['192.0.0.192'],
            'IPv4 multicast' => ['224.0.0.1'],
            'IPv4 broadcast' => ['255.255.255.255'],
            'IPv6 loopback' => ['::1'],
            'IPv6 unspecified' => ['::'],
            'IPv6 link-local' => ['fe80::1'],
            'IPv6 ULA' => ['fc00::1'],
            'the AWS IPv6 metadata service' => ['fd00:ec2::254'],
            'IPv6 multicast' => ['ff02::1'],
            'IPv4-mapped loopback' => ['::ffff:127.0.0.1'],
            'IPv4-mapped loopback in hex' => ['::ffff:7f00:1'],
            'NAT64 of the metadata service' => ['64:ff9b::a9fe:a9fe'],
            '6to4 of a private address' => ['2002:a00:1::1'],
        ];
    }

    #[DataProvider('blockedAddresses')]
    public function test_a_host_that_resolves_to_a_blocked_address_is_refused(string $ip): void
    {
        $this->dns['evil.example.com'] = [$ip];

        $this->assertNotNull(WebhookUrl::error('webhook', 'https://evil.example.com/hook'), $ip);
    }

    #[DataProvider('blockedAddresses')]
    public function test_a_blocked_ip_literal_is_refused(string $ip): void
    {
        $host = str_contains($ip, ':') ? "[{$ip}]" : $ip;

        $this->assertNotNull(WebhookUrl::error('webhook', "http://{$host}/hook"), $ip);
    }

    public function test_a_host_with_only_an_aaaa_record_is_checked(): void
    {
        // gethostbyname() reads A records only, so it did not see this record.
        $this->dns['v6only.example.com'] = ['fd00:ec2::254'];

        $this->assertNotNull(WebhookUrl::error('webhook', 'https://v6only.example.com/hook'));
    }

    public function test_one_blocked_record_among_public_records_blocks_the_host(): void
    {
        $this->dns['mixed.example.com'] = ['93.184.215.14', '2606:2800:220:1::1', '::1'];

        $this->assertNotNull(WebhookUrl::error('webhook', 'https://mixed.example.com/hook'));
    }

    public function test_a_host_with_no_address_is_refused(): void
    {
        $this->assertNotNull(WebhookUrl::error('webhook', 'https://nothing.example.com/hook'));
    }

    public function test_public_addresses_of_both_families_are_allowed(): void
    {
        $this->dns['dual.example.com'] = ['93.184.215.14', '2606:2800:220:1:248:1893:25c8:1946'];

        $this->assertNull(WebhookUrl::error('webhook', 'https://dual.example.com/hook'));
        $this->assertNull(WebhookUrl::error('webhook', 'http://[2606:2800:220:1:248:1893:25c8:1946]/hook'));
    }

    public function test_the_opt_in_allows_private_networks_but_never_loopback_or_metadata(): void
    {
        config(['rustybar.webhooks.allow_private' => true]);

        foreach (['10.0.0.5', '172.20.1.1', '192.168.1.10', '100.64.0.1', 'fc00::1'] as $ip) {
            $this->dns['internal.example.com'] = [$ip];
            $this->assertNull(WebhookUrl::error('webhook', 'https://internal.example.com/hook'), $ip);
        }

        foreach (['127.0.0.1', '::1', '169.254.169.254', 'fd00:ec2::254', '100.100.100.200', '0.0.0.0', 'fe80::1', '224.0.0.1'] as $ip) {
            $this->dns['internal.example.com'] = [$ip];
            $this->assertNotNull(WebhookUrl::error('webhook', 'https://internal.example.com/hook'), $ip);
        }
    }

    public function test_slack_and_discord_urls_get_the_same_address_check(): void
    {
        $this->assertNull(WebhookUrl::error('slack', 'https://hooks.slack.com/services/T0/B0/x'));
        $this->assertNull(WebhookUrl::error('discord', 'https://discord.com/api/webhooks/1/abc'));

        $this->dns['hooks.slack.com'] = ['10.0.0.1'];
        $this->dns['discord.com'] = ['::1'];

        $this->assertNotNull(WebhookUrl::error('slack', 'https://hooks.slack.com/services/T0/B0/x'));
        $this->assertNotNull(WebhookUrl::error('discord', 'https://discord.com/api/webhooks/1/abc'));
    }

    public function test_the_channel_form_refuses_a_private_webhook_by_default(): void
    {
        [$user] = $this->workspace(Organization::ROLE_ADMIN);
        $this->dns['internal.example.com'] = ['10.0.0.5'];

        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'http://10.0.0.5/hook'])->assertSessionHasErrors('url');
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'https://internal.example.com/hook'])->assertSessionHasErrors('url');
        $this->actingAs($user)->post('/channels', ['type' => 'webhook', 'name' => 'W', 'url' => 'http://[::1]:8080/hook'])->assertSessionHasErrors('url');
    }

    /**
     * @return array<string, array{string, string, string}>
     */
    public static function senders(): array
    {
        return [
            'webhook' => ['webhook', 'https://hooks.example.com/rustybar', 'hooks.example.com:443:93.184.215.14'],
            'slack' => ['slack', 'https://hooks.slack.com/services/T0/B0/x', 'hooks.slack.com:443:54.230.1.1'],
            'discord' => ['discord', 'https://discord.com/api/webhooks/1/abc', 'discord.com:443:162.159.128.233'],
        ];
    }

    #[DataProvider('senders')]
    public function test_the_connection_is_pinned_to_the_checked_address(string $type, string $url, string $resolve): void
    {
        [, , $organization] = $this->workspace();
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => $type, 'config' => ['url' => $url, 'secret' => 'whsec_test']]);
        $options = null;
        Http::fake(function (Request $request, array $sent) use (&$options) {
            $options = $sent;

            return Http::response('ok');
        });

        app(ChannelSenders::class)->deliver($channel, AlertMessage::test($channel));

        $this->assertSame([$resolve], $options['curl'][CURLOPT_RESOLVE] ?? null);
        $this->assertFalse($options['allow_redirects'] ?? true);
    }

    public function test_an_ipv6_address_is_pinned_in_brackets_after_the_ipv4_address(): void
    {
        [, , $organization] = $this->workspace();
        $this->dns['dual.example.com'] = ['2606:2800:220:1::1', '93.184.215.14'];
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => 'webhook', 'config' => ['url' => 'http://dual.example.com:8443/x', 'secret' => 'whsec_test']]);
        $options = null;
        Http::fake(function (Request $request, array $sent) use (&$options) {
            $options = $sent;

            return Http::response('ok');
        });

        app(ChannelSenders::class)->deliver($channel, AlertMessage::test($channel));

        $this->assertSame(['dual.example.com:8443:93.184.215.14,[2606:2800:220:1::1]'], $options['curl'][CURLOPT_RESOLVE]);
    }

    #[DataProvider('senders')]
    public function test_a_dns_answer_that_changed_after_the_save_stops_the_send(string $type, string $url, string $pin): void
    {
        [, , $organization] = $this->workspace();
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => $type, 'config' => ['url' => $url, 'secret' => 'whsec_test']]);
        Http::fake(['*' => Http::response('ok')]);
        $this->dns[(string) parse_url($url, PHP_URL_HOST)] = ['169.254.169.254'];

        try {
            app(ChannelSenders::class)->deliver($channel, AlertMessage::test($channel));
            $this->fail('The send did not stop.');
        } catch (RuntimeException) {
            // The sender refuses the new address.
        }

        Http::assertNothingSent();
        $this->assertStringContainsString('must not point to', (string) $channel->fresh()->last_error);
    }

    public function test_a_failed_send_shows_the_status_code_but_never_the_response_body(): void
    {
        [$user, , $organization] = $this->workspace();
        Http::fake(['*' => Http::response('root:x:0:0:secret-internal-body', 500)]);
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => 'webhook', 'config' => ['url' => 'https://hooks.example.com/rustybar', 'secret' => 'whsec_test']]);

        $response = $this->actingAs($user)->post("/channels/{$channel->id}/test");

        $response->assertInertiaFlash('toast.type', 'error');
        $session = (string) json_encode($response->baseResponse->getSession()?->all() ?? []);
        $this->assertStringNotContainsString('secret-internal-body', $session);
        $this->assertStringContainsString('HTTP 500', $session);
        $this->assertStringNotContainsString('secret-internal-body', (string) $channel->fresh()->last_error);
        $this->assertStringContainsString('HTTP 500', (string) $channel->fresh()->last_error);
    }

    public function test_a_connection_error_does_not_show_the_address_or_the_port(): void
    {
        [, , $organization] = $this->workspace();
        Http::fake(fn () => throw new ConnectionException('cURL error 7: Failed to connect to 93.184.215.14 port 443'));
        $channel = NotificationChannel::factory()->for($organization)->create(['type' => 'webhook', 'config' => ['url' => 'https://hooks.example.com/rustybar', 'secret' => 'whsec_test']]);

        try {
            app(ChannelSenders::class)->deliver($channel, AlertMessage::test($channel));
        } catch (Throwable) {
            // The queue tries again.
        }

        $this->assertNotNull($channel->fresh()->last_error);
        $this->assertStringNotContainsString('93.184.215.14', (string) $channel->fresh()->last_error);
    }
}
