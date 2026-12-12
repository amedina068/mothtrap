<?php

namespace Tests\Feature\Alerts;

use App\Alerts\AlertMessage;
use App\Alerts\ChannelSenders;
use App\Alerts\WebhookUrl;
use App\Mail\AlertMail;
use App\Models\NotificationChannel;
use App\Models\Organization;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Http\Client\Request;
use Illuminate\Support\Facades\Http;
use Tests\TestCase;

/**
 * The event text comes from the monitored app, so an attacker controls it.
 * Each sender must show it as plain text: no mention, no link, no markup.
 */
class AlertMessageInjectionTest extends TestCase
{
    use RefreshDatabase;

    private const HOSTILE = '<!channel> <!here> <@U012AB3CD> <https://evil.example.com|Open the issue> [click](https://evil.example.com) & `x` *bold* <b>html</b> @everyone';

    protected function setUp(): void
    {
        parent::setUp();

        Http::preventStrayRequests();
        WebhookUrl::resolveUsing(fn (): array => ['93.184.215.14']);
    }

    protected function tearDown(): void
    {
        WebhookUrl::resolveUsing(null);

        parent::tearDown();
    }

    private function message(): AlertMessage
    {
        return AlertMessage::fromArray([
            'type' => 'issue.new',
            'delivery_id' => 'd-1',
            'created_at' => '2026-12-11T10:00:00Z',
            'project' => ['id' => 1, 'name' => 'Checkout'],
            'issue' => [
                'id' => 7,
                'title' => self::HOSTILE,
                'culprit' => 'app/Http/`Controller` <!here> | [x](https://evil.example.com)',
                'level' => 'error',
                'status' => 'unresolved',
                'times_seen' => 3,
                'first_seen' => '2026-12-11T09:00:00Z',
                'last_seen' => '2026-12-11T10:00:00Z',
                'url' => 'http://localhost:8080/projects/1/issues/7',
            ],
            'event' => ['event_id' => 'e-1', 'environment' => '<!channel>', 'release' => '1.0`<@U1>`'],
            'rule' => ['name' => 'All'],
            'data' => [],
        ]);
    }

    private function channel(string $type, string $url): NotificationChannel
    {
        return NotificationChannel::factory()->for(Organization::factory())->create(['type' => $type, 'config' => ['url' => $url]]);
    }

    public function test_slack_shows_a_hostile_title_as_plain_text(): void
    {
        Http::fake(['*' => Http::response('ok')]);

        app(ChannelSenders::class)->deliver($this->channel('slack', 'https://hooks.slack.com/services/T0/B0/x'), $this->message());

        Http::assertSent(function (Request $request): bool {
            $block = $request['blocks'][0]['text'];
            $all = $request['text']."\n".$block['text'];

            // Each raw control sequence is gone: < and > are escaped, so Slack
            // shows no mention and no link.
            foreach (['<!channel>', '<!here>', '<@U012AB3CD>', '<https://evil.example.com', '<@U1>'] as $raw) {
                $this->assertStringNotContainsString($raw, $all);
            }

            $this->assertStringContainsString('&lt;!channel&gt;', $block['text']);
            $this->assertStringContainsString('&lt;!channel&gt;', $request['text']);
            $this->assertStringContainsString('&amp;', $block['text']);
            $this->assertTrue($block['verbatim']);
            $this->assertFalse($request['unfurl_links']);
            $this->assertFalse($request['unfurl_media']);

            // A fact in a code span has no backtick, so it cannot close the span.
            $this->assertStringContainsString('Culprit: `app/Http/Controller &lt;!here&gt; | [x](https://evil.example.com)`', $block['text']);
            $this->assertStringContainsString('Release: `1.0&lt;@U1&gt;`', $block['text']);

            // The link of the app stays a link.
            $this->assertStringContainsString('<http://localhost:8080/projects/1/issues/7|Open the issue>', $block['text']);

            return true;
        });
    }

    public function test_discord_shows_a_hostile_title_as_plain_text(): void
    {
        Http::fake(['*' => Http::response('ok')]);

        app(ChannelSenders::class)->deliver($this->channel('discord', 'https://discord.com/api/webhooks/1/abc'), $this->message());

        Http::assertSent(function (Request $request): bool {
            $this->assertSame(['parse' => []], $request['allowed_mentions']);

            $fields = collect($request['embeds'][0]['fields'])->pluck('value', 'name');

            // A field value is one code span with no backtick, so Discord
            // shows no masked link and no formatting.
            $this->assertSame('`app/Http/Controller <!here> | [x](https://evil.example.com)`', $fields['Culprit']);
            $this->assertSame('`1.0<@U1>`', $fields['Release']);

            // An embed title shows no masked link. The markdown characters are
            // escaped, so the title shows no formatting either.
            $title = $request['embeds'][0]['title'];
            $this->assertStringContainsString('\[click\]\(https://evil.example.com\)', $title);
            $this->assertStringContainsString('\*bold\*', $title);

            return true;
        });
    }

    public function test_the_email_shows_a_hostile_title_as_plain_text(): void
    {
        $mail = new AlertMail($this->message());
        $text = $mail->render();

        // The email has only a text/plain part, so a mail client renders no
        // markup and no Markdown link. The text shows as sent.
        $this->assertSame('mail.alert', $mail->content()->text);
        $this->assertNull($mail->content()->html);
        $this->assertNull($mail->content()->markdown);
        $this->assertStringContainsString(self::HOSTILE, $text);
        $this->assertStringNotContainsString('&lt;', $text);

        // A fact is one line, so a | or a line break in a value adds nothing.
        $this->assertStringContainsString("\nCulprit: app/Http/`Controller` <!here> | [x](https://evil.example.com)\n", $text);

        // The link of the app is on its own line.
        $this->assertStringContainsString("\nOpen the issue: http://localhost:8080/projects/1/issues/7\n", $text);
    }
}
