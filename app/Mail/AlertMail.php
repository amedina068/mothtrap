<?php

namespace App\Mail;

use App\Alerts\AlertMessage;
use Illuminate\Bus\Queueable;
use Illuminate\Mail\Mailable;
use Illuminate\Mail\Mailables\Content;
use Illuminate\Mail\Mailables\Envelope;
use Illuminate\Queue\SerializesModels;
use Illuminate\Support\Str;

class AlertMail extends Mailable
{
    use Queueable, SerializesModels;

    public function __construct(public AlertMessage $alert) {}

    public function envelope(): Envelope
    {
        return new Envelope(
            subject: Str::limit($this->alert->headline().': '.$this->alert->summary(), 180),
        );
    }

    /**
     * The alert is plain text, so the event text needs no escape: a mail
     * client does not render Markdown or HTML in a text/plain part.
     */
    public function content(): Content
    {
        return new Content(
            text: 'mail.alert',
            with: [
                'headline' => self::line($this->alert->headline()),
                'summary' => self::line($this->alert->summary()),
                'facts' => array_map(self::line(...), $this->alert->facts()),
                'url' => $this->alert->url(),
            ],
        );
    }

    /**
     * Makes each line break of the event text a space. The text comes from
     * the monitored app, so it cannot add a line, for example a false
     * "Open the issue" link.
     */
    private static function line(string $text): string
    {
        return trim((string) preg_replace('/\s+/u', ' ', $text));
    }
}
