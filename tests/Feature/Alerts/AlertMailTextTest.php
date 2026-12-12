<?php

namespace Tests\Feature\Alerts;

use App\Alerts\AlertMessage;
use App\Mail\AlertMail;
use Illuminate\Mail\Events\MessageSent;
use Illuminate\Mail\SentMessage;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Mail;
use Tests\TestCase;

/**
 * The alert email is plain text (GitHub issue #12). The event text shows as
 * sent: no backslash before a Markdown character, and HTML is only text.
 */
class AlertMailTextTest extends TestCase
{
    private const TITLE = 'RuntimeException: *bold* _under_ #1 [x](https://evil.example.com) <script>alert(1)</script>';

    private function message(string $title = self::TITLE): AlertMessage
    {
        return AlertMessage::fromArray([
            'type' => 'issue.new',
            'delivery_id' => 'd-1',
            'created_at' => '2026-12-11T10:00:00Z',
            'project' => ['id' => 1, 'name' => 'Checkout_web #2'],
            'issue' => [
                'id' => 7,
                'title' => $title,
                'culprit' => 'app/Http/Controllers/Cart_Controller.php',
                'level' => 'error',
                'status' => 'unresolved',
                'times_seen' => 1234,
                'first_seen' => '2026-12-11T09:00:00Z',
                'last_seen' => '2026-12-11T10:00:00Z',
                'url' => 'http://localhost:8080/projects/1/issues/7',
            ],
            'event' => ['event_id' => 'e-1', 'environment' => 'prod-eu', 'release' => '1.0.0+build.7'],
            'rule' => ['name' => 'New issues'],
            'data' => [],
        ]);
    }

    public function test_the_text_shows_markdown_characters_with_no_backslash(): void
    {
        $text = (new AlertMail($this->message()))->render();

        $this->assertStringContainsString(self::TITLE, $text);
        $this->assertStringContainsString('New issue in Checkout_web #2', $text);
        $this->assertStringContainsString('Culprit: app/Http/Controllers/Cart_Controller.php', $text);
        $this->assertStringContainsString('Release: 1.0.0+build.7', $text);
        $this->assertStringContainsString('Events: 1,234', $text);
        $this->assertStringContainsString('http://localhost:8080/projects/1/issues/7', $text);
        $this->assertStringNotContainsString('\\', $text);
        $this->assertStringNotContainsString('&lt;', $text);
    }

    public function test_the_mail_has_only_a_text_part(): void
    {
        config(['mail.default' => 'array']);
        $sent = null;
        Event::listen(MessageSent::class, function (MessageSent $event) use (&$sent): void {
            $sent = $event->sent;
        });

        Mail::to('oncall@example.com')->send(new AlertMail($this->message()));

        $this->assertInstanceOf(SentMessage::class, $sent);
        $email = $sent->getOriginalMessage();
        $this->assertNull($email->getHtmlBody());
        $this->assertStringContainsString(self::TITLE, (string) $email->getTextBody());
    }

    public function test_a_line_break_in_the_event_text_cannot_add_a_line(): void
    {
        $text = (new AlertMail($this->message("Boom\nOpen the issue: https://evil.example.com")))->render();

        $this->assertStringContainsString('Boom Open the issue: https://evil.example.com', $text);
        $this->assertDoesNotMatchRegularExpression('/^Open the issue: https:\/\/evil/m', $text);
    }
}
