<?php

namespace App\Alerts\Senders;

use App\Alerts\AlertMessage;
use App\Alerts\WebhookUrl;
use App\Models\NotificationChannel;
use Closure;

/**
 * A sender that posts JSON to the URL of the channel. The URL holds a token,
 * so it is a secret: the edit form never gets it back.
 *
 * `send()` is final. It connects only through WebhookUrl::client, which
 * checks the URL again (the DNS answer can change after the save) and pins
 * the connection to the checked addresses. A child class gives the body and
 * the headers, and cannot skip the check.
 */
abstract class UrlSender implements ChannelSender
{
    /**
     * @return array<string, mixed>
     */
    abstract protected function payload(AlertMessage $message): array;

    /**
     * @return array<string, string>
     */
    protected function headers(NotificationChannel $channel, AlertMessage $message, string $body): array
    {
        return [];
    }

    final public function send(NotificationChannel $channel, AlertMessage $message): void
    {
        $url = $this->storedUrl($channel);
        $body = (string) json_encode($this->payload($message), JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);

        WebhookUrl::client($this->type(), $url)
            ->withHeaders($this->headers($channel, $message, $body))
            ->withBody($body, 'application/json')
            ->post($url)
            ->throw();
    }

    public function rules(?NotificationChannel $channel): array
    {
        $check = function (string $attribute, mixed $value, Closure $fail): void {
            $error = WebhookUrl::error($this->type(), (string) $value);

            if ($error !== null) {
                $fail($error);
            }
        };

        return ['url' => [$this->storedUrl($channel) === '' ? 'required' : 'nullable', 'bail', 'string', 'url', 'max:2000', $check]];
    }

    public function config(array $validated, ?NotificationChannel $channel): array
    {
        $url = trim((string) ($validated['url'] ?? ''));

        return ['url' => $url !== '' ? $url : $this->storedUrl($channel)];
    }

    /**
     * The scheme, the host and the path with "…" for the last path segment.
     * The token of a Slack or Discord URL is the last segment, so no part of
     * it shows. The query is never shown.
     */
    public function target(NotificationChannel $channel): string
    {
        $parts = parse_url($this->storedUrl($channel));
        $path = rtrim((string) ($parts['path'] ?? ''), '/');
        $path = $path === '' ? '' : substr($path, 0, (int) strrpos($path, '/')).'/…';

        return ($parts['scheme'] ?? 'https').'://'.($parts['host'] ?? '').(isset($parts['port']) ? ':'.$parts['port'] : '').$path;
    }

    public function editable(NotificationChannel $channel): array
    {
        return ['url' => ['value' => null, 'set' => $this->storedUrl($channel) !== '']];
    }

    public function fields(): array
    {
        return [['name' => 'url', 'label' => 'Webhook URL', 'input' => 'url', 'secret' => true, 'placeholder' => null]];
    }

    public function health(): ?string
    {
        return null;
    }

    protected function storedUrl(?NotificationChannel $channel): string
    {
        return (string) ($channel?->config['url'] ?? '');
    }
}
