<?php

namespace Tests\Unit\Alerts;

use App\Alerts\ChannelSenders;
use App\Alerts\Senders\ChannelSender;
use App\Alerts\Senders\UrlSender;
use ReflectionClass;
use Tests\TestCase;

/**
 * A sender that posts to a URL must pass the SSRF check of WebhookUrl. The
 * only path to the network is the final UrlSender::send, which connects
 * through WebhookUrl::client. A new sender cannot skip the check.
 */
class UrlSenderArchitectureTest extends TestCase
{
    public function test_url_sender_send_is_final_and_uses_the_checked_client(): void
    {
        $send = (new ReflectionClass(UrlSender::class))->getMethod('send');

        $this->assertTrue($send->isFinal());
        $this->assertStringContainsString('WebhookUrl::client(', $this->source(UrlSender::class));
    }

    public function test_every_sender_with_a_url_extends_url_sender(): void
    {
        $senders = $this->senderClasses();
        $this->assertNotEmpty($senders);

        foreach ($senders as $class) {
            $source = $this->source($class);
            $inputs = array_column(app($class)->fields(), 'input');
            $usesUrl = in_array('url', $inputs, true) || preg_match('/\bHttp::|PendingRequest|Client\\\\Factory|curl_|Guzzle|file_get_contents|fopen|fsockopen|stream_socket/', $source) === 1;

            if ($usesUrl) {
                $this->assertTrue(is_subclass_of($class, UrlSender::class), "{$class} sends to a URL, so it must extend UrlSender.");
            }

            $this->assertStringNotContainsString('Http::', $source, "{$class} must not make its own HTTP client.");
        }
    }

    public function test_every_sender_class_is_registered(): void
    {
        $senders = app(ChannelSenders::class);
        $registered = array_map(fn (string $type): string => $senders->for($type)::class, $senders->types());

        $this->assertEqualsCanonicalizing($this->senderClasses(), $registered);
        $this->assertSame($senders, app(ChannelSenders::class));
    }

    /**
     * @return list<class-string<ChannelSender>>
     */
    private function senderClasses(): array
    {
        $classes = [];

        foreach (glob(app_path('Alerts/Senders/*.php')) ?: [] as $file) {
            $class = 'App\\Alerts\\Senders\\'.basename($file, '.php');
            $reflection = new ReflectionClass($class);

            if ($reflection->isInstantiable() && $reflection->implementsInterface(ChannelSender::class)) {
                $classes[] = $class;
            }
        }

        return $classes;
    }

    private function source(string $class): string
    {
        return (string) file_get_contents((string) (new ReflectionClass($class))->getFileName());
    }
}
