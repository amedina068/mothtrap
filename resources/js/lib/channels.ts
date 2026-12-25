import type { LucideIcon } from 'lucide-react';
import { Mail, MessageSquare, Send, Webhook } from 'lucide-react';

/** The label, the icon and the form hint of each channel type. */
export const CHANNEL_TYPES: Record<
    string,
    { label: string; icon: LucideIcon; hint: string }
> = {
    email: {
        label: 'Email',
        icon: Mail,
        hint: 'Sends with the mail settings of this instance (MAIL_MAILER).',
    },
    slack: {
        label: 'Slack',
        icon: MessageSquare,
        hint: 'Make an incoming webhook in Slack. The URL starts with https://hooks.slack.com/.',
    },
    discord: {
        label: 'Discord',
        icon: MessageSquare,
        hint: 'In Discord, open the channel settings, then Integrations, then Webhooks.',
    },
    telegram: {
        label: 'Telegram',
        icon: Send,
        hint: 'Make a bot with @BotFather. Copy its token. Add the bot to the group or the channel. A group chat ID starts with a minus sign.',
    },
    webhook: {
        label: 'Webhook',
        icon: Webhook,
        hint: 'A signed JSON POST to your URL. Check the X-Mothtrap-Signature header with the signing secret.',
    },
};

export function channelTypeLabel(type: string): string {
    return CHANNEL_TYPES[type]?.label ?? type;
}

/** QA-mobile-2: each channel button is 44 px high on a touch screen. */
export const CHANNEL_BUTTON_CLASS = 'pointer-coarse:h-11';

const DISCORD_URL =
    /^https:\/\/((ptb|canary)\.)?discord(app)?\.com\/api\/webhooks\//i;

/** A new channel from one text, as `POST /channels` takes it. */
export type DetectedChannel = { type: string; name: string } & (
    { address: string } | { url: string }
);

/** The most characters of a name, as the server accepts. */
const NAME_LIMIT = 255;

/**
 * The automatic name of a channel that a person adds for a project, for
 * example "Slack (Shop)". The channels of two clients get different names.
 */
export function projectChannelName(name: string, project: string): string {
    const room = NAME_LIMIT - name.length - ' ()'.length;
    const text = [...project];
    const short =
        text.length > room
            ? `${text.slice(0, Math.max(room - 1, 0)).join('')}…`
            : project;

    return [...`${name} (${short})`].slice(0, NAME_LIMIT).join('');
}

/**
 * Finds the channel type of an email address or a webhook URL, or null for
 * another text. The name never has a secret part of the URL. The server
 * checks the value.
 */
export function detectChannel(text: string): DetectedChannel | null {
    const value = text.trim();

    if (/^https?:\/\//i.test(value)) {
        if (/^https:\/\/hooks\.slack\.com\//i.test(value)) {
            return { type: 'slack', name: 'Slack', url: value };
        }

        if (DISCORD_URL.test(value)) {
            return { type: 'discord', name: 'Discord', url: value };
        }

        return URL.canParse(value)
            ? { type: 'webhook', name: new URL(value).host, url: value }
            : null;
    }

    return /^[^\s@/]+@[^\s@/]+$/.test(value)
        ? { type: 'email', name: value, address: value }
        : null;
}
