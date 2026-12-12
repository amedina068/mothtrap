<?php

namespace App\Alerts\Senders;

use App\Alerts\AlertMessage;
use App\Models\NotificationChannel;
use Illuminate\Support\Str;

/**
 * Posts the alert to a Discord webhook as one embed.
 *
 * The event text comes from the monitored app. `allowed_mentions` stops each
 * ping. The title escapes the markdown characters, and each field is one code
 * span with no backtick. Then the text cannot make a masked link.
 */
class DiscordSender extends UrlSender
{
    private const COLORS = [
        'fatal' => 0xB91C1C,
        'error' => 0xDC2626,
        'warning' => 0xD97706,
        'info' => 0x2563EB,
        'debug' => 0x737373,
    ];

    public function type(): string
    {
        return NotificationChannel::TYPE_DISCORD;
    }

    protected function payload(AlertMessage $message): array
    {
        $level = $message->data['issue']['level'] ?? 'info';
        $fields = [];

        foreach ($message->facts() as $label => $value) {
            $fields[] = ['name' => $label, 'value' => '`'.Str::limit(str_replace('`', '', $value), 1000).'`', 'inline' => true];
        }

        return [
            'content' => self::escape($message->headline()),
            'allowed_mentions' => ['parse' => []],
            'embeds' => [array_filter([
                'title' => Str::limit(self::escape($message->summary()), 250),
                'url' => $message->url(),
                'color' => self::COLORS[$level] ?? self::COLORS['info'],
                'fields' => $fields,
            ], fn (mixed $value): bool => $value !== null && $value !== [])],
        ];
    }

    /**
     * Puts a backslash before each markdown character of Discord.
     */
    public static function escape(string $text): string
    {
        return (string) preg_replace('/([\\\\*_~`|>\[\]()#<-])/', '\\\\$1', $text);
    }
}
