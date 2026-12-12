<?php

namespace App\Alerts\Senders;

use App\Alerts\AlertMessage;
use App\Mail\AlertMail;
use App\Models\NotificationChannel;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Str;

/**
 * Sends the alert to the address in the channel config with the mailer of
 * the instance (MAIL_MAILER).
 */
class EmailSender implements ChannelSender
{
    public function type(): string
    {
        return NotificationChannel::TYPE_EMAIL;
    }

    public function rules(?NotificationChannel $channel): array
    {
        return ['address' => ['required', 'email', 'max:255']];
    }

    public function config(array $validated, ?NotificationChannel $channel): array
    {
        return ['address' => Str::lower(trim((string) $validated['address']))];
    }

    public function target(NotificationChannel $channel): string
    {
        return $this->address($channel);
    }

    public function editable(NotificationChannel $channel): array
    {
        return ['address' => ['value' => $this->address($channel), 'set' => $this->address($channel) !== '']];
    }

    public function fields(): array
    {
        return [['name' => 'address', 'label' => 'Email address', 'input' => 'email', 'secret' => false, 'placeholder' => 'alerts@example.com']];
    }

    public function health(): ?string
    {
        return null;
    }

    public function send(NotificationChannel $channel, AlertMessage $message): void
    {
        Mail::to($this->address($channel))->send(new AlertMail($message));
    }

    private function address(NotificationChannel $channel): string
    {
        return (string) ($channel->config['address'] ?? '');
    }
}
