<?php

namespace Tests\Feature\Alerts;

use App\Alerts\Senders\EmailSender;
use App\Alerts\WebhookUrl;
use App\Models\NotificationChannel;
use App\Models\Organization;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Http\Client\ConnectionException;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Mail;
use Illuminate\Testing\TestResponse;
use Inertia\Testing\AssertableInertia as Assert;
use PHPUnit\Framework\Attributes\DataProvider;
use Symfony\Component\Mailer\Exception\TransportException;
use Symfony\Component\Mailer\SentMessage;
use Symfony\Component\Mailer\Transport\AbstractTransport;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The result of "Send a test" says what happened: delivered, queued or
 * logged. A failure shows a fixed sentence and the status, never the answer
 * of the destination or the text of the exception.
 */
class ChannelTestResultTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    public const SECRET = 'remote-secret-7f3a';

    private User $admin;

    protected function setUp(): void
    {
        parent::setUp();

        Http::preventStrayRequests();
        WebhookUrl::resolveUsing(fn (string $host): string => '93.184.215.14');
    }

    protected function tearDown(): void
    {
        WebhookUrl::resolveUsing(null);

        parent::tearDown();
    }

    /**
     * @return array<string, array{array<string, mixed>, bool}>
     */
    public static function mailers(): array
    {
        return [
            'smtp' => [['mail.default' => 'smtp'], false],
            'log' => [['mail.default' => 'log'], true],
            'array' => [['mail.default' => 'array'], true],
            'failover with only log' => [['mail.default' => 'failover', 'mail.mailers.failover.mailers' => ['log']], true],
            'failover with smtp, then log' => [['mail.default' => 'failover', 'mail.mailers.failover.mailers' => ['smtp', 'log']], false],
            'failover with log first' => [['mail.default' => 'failover', 'mail.mailers.failover.mailers' => ['log', 'smtp']], true],
        ];
    }

    /**
     * @param  array<string, mixed>  $config
     */
    #[DataProvider('mailers')]
    public function test_the_email_health_reads_the_mailer(array $config, bool $logging): void
    {
        config($config);

        $health = app(EmailSender::class)->health();

        $logging ? $this->assertNotNull($health) : $this->assertNull($health);
    }

    public function test_the_pages_share_the_mail_health(): void
    {
        [$user] = $this->workspace();

        config(['mail.default' => 'log']);
        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page
            ->where('mail_health', 'Mail is set to log. Email alerts are written to the log, not sent. Set MAIL_MAILER to a mailer that sends email.'));

        config(['mail.default' => 'smtp']);
        $this->actingAs($user)->get('/channels')->assertInertia(fn (Assert $page) => $page->where('mail_health', null));
    }

    public function test_a_guest_does_not_get_the_mail_health(): void
    {
        $this->workspace();
        config(['mail.default' => 'log']);

        $this->get('/login')->assertInertia(fn (Assert $page) => $page->where('mail_health', null));
    }

    public function test_an_email_test_with_the_log_mailer_says_logged_not_sent(): void
    {
        config(['mail.default' => 'log']);
        $channel = $this->channel('email', ['address' => 'alerts@example.com']);

        $this->sendTest($channel)
            ->assertInertiaFlash('toast.type', 'warning')
            ->assertInertiaFlash('toast.message', 'Test email logged, not sent. Set MAIL_MAILER to a mailer that sends email.');
    }

    public function test_an_email_test_with_the_array_mailer_says_not_sent(): void
    {
        $channel = $this->channel('email', ['address' => 'alerts@example.com']);

        $this->sendTest($channel)
            ->assertInertiaFlash('toast.type', 'warning')
            ->assertInertiaFlash('toast.message', 'Test email kept in memory, not sent. Set MAIL_MAILER to a mailer that sends email.');
    }

    public function test_an_email_test_with_a_real_mailer_says_queued(): void
    {
        config(['mail.default' => 'smtp']);
        Mail::fake();
        $channel = $this->channel('email', ['address' => 'alerts@example.com']);

        $this->sendTest($channel)
            ->assertInertiaFlash('toast.type', 'success')
            ->assertInertiaFlash('toast.message', 'Test email queued. The mail server accepted it for On call.');
    }

    public function test_a_webhook_test_says_delivered(): void
    {
        Http::fake(['*' => Http::response('ok')]);
        $channel = $this->channel('slack', ['url' => 'https://hooks.slack.com/services/T0/B0/'.self::SECRET]);

        $this->sendTest($channel)
            ->assertInertiaFlash('toast.type', 'success')
            ->assertInertiaFlash('toast.message', 'Test notification delivered to On call.');
    }

    /**
     * @return array<string, array{string, string, int, string}>
     */
    public static function failures(): array
    {
        return [
            'slack 404' => ['slack', 'https://hooks.slack.com/services/T0/B0/x', 404, 'Slack returned HTTP 404. Check the webhook URL.'],
            'slack 429' => ['slack', 'https://hooks.slack.com/services/T0/B0/x', 429, 'Slack returned HTTP 429. It limits the rate of messages. Try again in a minute.'],
            'discord 404' => ['discord', 'https://discord.com/api/webhooks/1/x', 404, 'Discord returned HTTP 404. Check the webhook URL.'],
            'discord 429' => ['discord', 'https://discord.com/api/webhooks/1/x', 429, 'Discord returned HTTP 429. It limits the rate of messages. Try again in a minute.'],
            'webhook 503' => ['webhook', 'https://hooks.example.com/r', 503, 'The webhook returned HTTP 503. The destination has a problem. Try again later.'],
        ];
    }

    #[DataProvider('failures')]
    public function test_a_failed_test_shows_a_fixed_sentence_and_the_status(string $type, string $url, int $status, string $message): void
    {
        Http::fake(['*' => Http::response('{"error":"'.self::SECRET.'"}', $status)]);
        $channel = $this->channel($type, ['url' => $url, 'secret' => 'whsec_test']);

        $this->sendTest($channel)
            ->assertInertiaFlash('toast.type', 'error')
            ->assertInertiaFlash('toast.message', $message);
        // One text for the toast and for the last error of the channel list.
        $this->assertSame($message, $channel->fresh()->last_error);
    }

    /**
     * @return array<string, array{string, string, string}>
     */
    public static function timeouts(): array
    {
        return [
            'slack' => ['slack', 'https://hooks.slack.com/services/T0/B0/'.self::SECRET, 'Slack'],
            'discord' => ['discord', 'https://discord.com/api/webhooks/1/'.self::SECRET, 'Discord'],
        ];
    }

    #[DataProvider('timeouts')]
    public function test_a_timeout_does_not_show_the_url_or_the_exception(string $type, string $url, string $label): void
    {
        Http::fake(fn () => throw new ConnectionException("cURL error 28: Operation timed out after 10001 milliseconds for {$url}"));
        $channel = $this->channel($type, ['url' => $url]);

        $message = "{$label} did not answer in 10 seconds, or rustybar could not connect to it. Check the URL, then try again.";

        $this->sendTest($channel)
            ->assertInertiaFlash('toast.type', 'error')
            ->assertInertiaFlash('toast.message', $message);
        $this->assertSame($message, $channel->fresh()->last_error);
    }

    public function test_a_mail_server_error_shows_and_keeps_the_code_and_not_the_text(): void
    {
        Mail::extend('refusing', fn () => new class extends AbstractTransport
        {
            protected function doSend(SentMessage $message): void
            {
                throw new TransportException('535 Authentication failed for '.ChannelTestResultTest::SECRET, 535);
            }

            public function __toString(): string
            {
                return 'refusing://';
            }
        });
        config(['mail.default' => 'refusing', 'mail.mailers.refusing' => ['transport' => 'refusing']]);
        $channel = $this->channel('email', ['address' => 'alerts@example.com']);

        $message = 'The mail server refused the email (code 535). Check the MAIL_* settings of this instance.';

        $this->sendTest($channel)
            ->assertInertiaFlash('toast.type', 'error')
            ->assertInertiaFlash('toast.message', $message);
        $this->assertSame($message, $channel->fresh()->last_error);
    }

    private function sendTest(NotificationChannel $channel): TestResponse
    {
        return $this->actingAs($this->admin)->post("/channels/{$channel->id}/test")->assertRedirect();
    }

    /**
     * @param  array<string, string>  $config
     */
    private function channel(string $type, array $config): NotificationChannel
    {
        [$this->admin, , $organization] = $this->workspace(Organization::ROLE_ADMIN);

        return NotificationChannel::factory()->for($organization)->create(['type' => $type, 'name' => 'On call', 'config' => $config]);
    }
}
