<?php

namespace App\Jobs;

use App\Alerts\AlertMessage;
use App\Alerts\ChannelSenders;
use App\Models\NotificationChannel;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;

/**
 * Sends one alert to one channel. The dispatcher queues one job for each
 * channel, so a slow channel does not hold the others.
 */
class SendAlertNotification implements ShouldQueue
{
    use Queueable;

    public int $tries = 3;

    public int $timeout = 30;

    /**
     * @param  array<string, mixed>  $message
     */
    public function __construct(public int $channelId, public array $message)
    {
        $this->afterCommit();
    }

    /**
     * @return list<int>
     */
    public function backoff(): array
    {
        return [10, 60, 300];
    }

    public function handle(ChannelSenders $senders): void
    {
        $channel = NotificationChannel::query()->find($this->channelId);

        if ($channel === null || ! $channel->is_active) {
            return;
        }

        $senders->deliver($channel, AlertMessage::fromArray($this->message));
    }
}
