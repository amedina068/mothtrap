<?php

namespace App\Alerts\Senders;

use App\Alerts\AlertMessage;
use App\Alerts\WebhookSignature;
use App\Models\NotificationChannel;
use Illuminate\Support\Str;

/**
 * Posts the alert as JSON to any URL, with an HMAC-SHA256 signature. The
 * headers are X-Rustybar-Event, X-Rustybar-Delivery, X-Rustybar-Timestamp
 * and X-Rustybar-Signature (see WebhookSignature).
 *
 * The config key `secret` is the signing secret. rustybar makes it on the
 * first save and on `rotate_secret`. The controller shows a new secret one
 * time.
 */
class WebhookSender extends UrlSender
{
    public const USER_AGENT = 'rustybar-webhook/1.0';

    protected ?int $targetPathLimit = null;

    public function type(): string
    {
        return NotificationChannel::TYPE_WEBHOOK;
    }

    public function rules(?NotificationChannel $channel): array
    {
        return parent::rules($channel) + ['rotate_secret' => ['sometimes', 'boolean']];
    }

    public function config(array $validated, ?NotificationChannel $channel): array
    {
        $secret = (string) ($channel?->config['secret'] ?? '');

        return parent::config($validated, $channel) + [
            'secret' => ! empty($validated['rotate_secret']) || $secret === '' ? 'whsec_'.Str::random(40) : $secret,
        ];
    }

    public function editable(NotificationChannel $channel): array
    {
        return parent::editable($channel) + ['secret' => ['value' => null, 'set' => ($channel->config['secret'] ?? '') !== '']];
    }

    protected function payload(AlertMessage $message): array
    {
        return $message->toArray();
    }

    protected function headers(NotificationChannel $channel, AlertMessage $message, string $body): array
    {
        $timestamp = (string) now()->timestamp;

        return [
            'User-Agent' => self::USER_AGENT,
            'X-Rustybar-Event' => (string) $message->data['type'],
            'X-Rustybar-Delivery' => (string) $message->data['delivery_id'],
            'X-Rustybar-Timestamp' => $timestamp,
            WebhookSignature::HEADER => WebhookSignature::sign($timestamp, $body, (string) ($channel->config['secret'] ?? '')),
        ];
    }
}
