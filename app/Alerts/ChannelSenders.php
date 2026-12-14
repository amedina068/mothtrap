<?php

namespace App\Alerts;

use App\Alerts\Senders\ChannelSender;
use App\Models\NotificationChannel;
use Illuminate\Http\Client\ConnectionException;
use Illuminate\Http\Client\RequestException;
use InvalidArgumentException;
use Symfony\Component\Mailer\Exception\TransportExceptionInterface;
use Throwable;

/**
 * The channel senders, keyed by type. AppServiceProvider registers it as a
 * singleton with the senders tagged `alerts.senders`.
 *
 * @phpstan-import-type Field from ChannelSender
 */
final class ChannelSenders
{
    /**
     * @var array<string, ChannelSender>
     */
    private array $senders = [];

    /**
     * @param  iterable<ChannelSender>  $senders
     */
    public function __construct(iterable $senders)
    {
        foreach ($senders as $sender) {
            $this->senders[$sender->type()] = $sender;
        }
    }

    /**
     * @return list<string>
     */
    public function types(): array
    {
        return array_keys($this->senders);
    }

    public function find(string $type): ?ChannelSender
    {
        return $this->senders[$type] ?? null;
    }

    public function for(string $type): ChannelSender
    {
        return $this->find($type) ?? throw new InvalidArgumentException("The channel type {$type} does not exist.");
    }

    /**
     * The form inputs of each type.
     *
     * @return array<string, list<Field>>
     */
    public function fields(): array
    {
        return array_map(fn (ChannelSender $sender): array => $sender->fields(), $this->senders);
    }

    /**
     * Sends the message and keeps the result on the channel: a failure
     * writes last_error, and a success clears it.
     *
     * A failure throws ChannelSendFailed with a safe message. The message
     * never holds the response body or the address of the destination.
     *
     * @throws ChannelSendFailed
     */
    public function deliver(NotificationChannel $channel, AlertMessage $message): void
    {
        try {
            $this->for($channel->type)->send($channel, $message);
        } catch (Throwable $exception) {
            $error = $this->safeMessage($exception, $channel);

            $channel->forceFill([
                'last_error' => mb_substr($error, 0, 1000),
                'last_error_at' => now(),
            ])->save();

            throw new ChannelSendFailed($error, 0, $exception);
        }

        if ($channel->last_error !== null) {
            $channel->forceFill(['last_error' => null, 'last_error_at' => null])->save();
        }
    }

    /**
     * The one text of a failure, for the channel list and for the toast of
     * "Send a test". It holds only a status code from the destination. The
     * body of an HTTP answer and the text of a mail server can hold a token
     * or data of an internal service, so the text never shows them.
     */
    private function safeMessage(Throwable $exception, NotificationChannel $channel): string
    {
        $destination = match ($channel->type) {
            NotificationChannel::TYPE_SLACK => 'Slack',
            NotificationChannel::TYPE_DISCORD => 'Discord',
            default => 'The webhook',
        };

        if ($exception instanceof RequestException) {
            $status = $exception->response->status();

            return match (true) {
                $status === 429 => "{$destination} returned HTTP 429. It limits the rate of messages. Try again in a minute.",
                $status >= 500 => "{$destination} returned HTTP {$status}. The destination has a problem. Try again later.",
                default => "{$destination} returned HTTP {$status}. Check the webhook URL.",
            };
        }

        return match (true) {
            $exception instanceof WebhookUrlRefused, $exception instanceof ChannelSendFailed => $exception->getMessage(),
            $exception instanceof ConnectionException => "{$destination} did not answer in 10 seconds, or rustybar could not connect to it. Check the URL, then try again.",
            $exception instanceof TransportExceptionInterface => 'The mail server refused the email'.($exception->getCode() > 0 ? " (code {$exception->getCode()})" : '').'. Check the MAIL_* settings of this instance.',
            default => 'The send failed ('.class_basename($exception).').',
        };
    }
}
