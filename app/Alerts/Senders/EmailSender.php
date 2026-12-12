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
    public const FIX = 'Set MAIL_MAILER to a mailer that sends email.';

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

    /**
     * The banner line when the mail stays on this server. It reads the
     * config only, because every page shares it.
     */
    public function health(): ?string
    {
        $transport = $this->localTransport();

        if ($transport === null) {
            return null;
        }

        $mailer = (string) config('mail.default');
        $setTo = $mailer === $transport ? "Mail is set to {$transport}." : "Mail is set to {$mailer}, and its first mailer is {$transport}.";
        $kept = $transport === 'log' ? 'written to the log' : 'kept in memory';

        return "{$setTo} Email alerts are {$kept}, not sent. ".self::FIX;
    }

    /**
     * The transport that keeps the mail on this server (`log` or `array`),
     * or null when the mail leaves the server.
     *
     * A failover mailer uses its next mailer only when a mailer fails. The
     * log and array mailers never fail, so the first mailer of a failover
     * decides.
     */
    public function localTransport(): ?string
    {
        $mailer = (string) config('mail.default');
        $seen = [];

        while (! in_array($mailer, $seen, true)) {
            $seen[] = $mailer;
            $transport = (string) config("mail.mailers.{$mailer}.transport", $mailer);

            if (in_array($transport, ['log', 'array'], true)) {
                return $transport;
            }

            if ($transport !== 'failover') {
                return null;
            }

            $mailers = config("mail.mailers.{$mailer}.mailers");
            $mailer = is_array($mailers) ? (string) ($mailers[0] ?? '') : '';
        }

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
