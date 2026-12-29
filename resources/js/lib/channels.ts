import type { LucideIcon } from 'lucide-react';
import { Mail, MessageSquare, Send, Siren, Webhook } from 'lucide-react';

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
    teams: {
        label: 'Microsoft Teams',
        icon: MessageSquare,
        hint: 'In Teams, open the menu (...) of the channel and click Workflows. Select "Send webhook alerts to a channel", save the workflow, and copy its webhook URL.',
    },
    google_chat: {
        label: 'Google Chat',
        icon: MessageSquare,
        hint: 'Open the space in Google Chat in a browser. Click the arrow next to its name, then Apps & integrations, then Add webhooks. Save the webhook and copy its link.',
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
    pagerduty: {
        label: 'PagerDuty',
        icon: Siren,
        hint: 'In PagerDuty, open the service, then Integrations. Add Events API V2 and copy its integration key. An alert opens an incident. When you resolve, mute or delete the issue, Mothtrap closes the incident.',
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

/** Why a channel does not deliver now, as the page knows it. */
export type ChannelProblem = 'paused' | 'no-email' | 'failed';

export const CHANNEL_PROBLEMS: Record<ChannelProblem, string> = {
    paused: 'paused',
    'no-email': 'email is not set up',
    failed: 'last send failed',
};

/**
 * `mailHealth` is the shared `mail_health` prop: it has a text when the
 * server sends no email.
 */
export function channelProblem(
    channel: { type: string; is_active: boolean; last_error: string | null },
    mailHealth: string | null | undefined,
): ChannelProblem | null {
    if (!channel.is_active) {
        return 'paused';
    }

    if (channel.type === 'email' && mailHealth) {
        return 'no-email';
    }

    return channel.last_error ? 'failed' : null;
}

/** QA-mobile-2: each channel button is 44 px high on a touch screen. */
export const CHANNEL_BUTTON_CLASS = 'pointer-coarse:h-11';

const DISCORD_URL =
    /^https:\/\/((ptb|canary)\.)?discord(app)?\.com\/api\/webhooks\//i;

/** The integration key of a PagerDuty service. */
const PAGERDUTY_KEY = /^[\w+-]{32}$/;

/**
 * The hosts of a Teams workflow, as `TEAMS_HOSTS` of the server has them, and
 * the hosts of the connectors that Microsoft retired. The server refuses an
 * old URL and says how to make a workflow.
 */
const TEAMS_HOST =
    /(\.api\.powerplatform\.com|\.logic\.azure\.(com|us|cn)|\.api\.(gov|high)\.powerplatform\.microsoft\.us|\.api\.appsplatform\.us|\.api\.powerplatform\.partner\.microsoftonline\.cn|\.webhook\.office\.com|^outlook\.office(365)?\.com)$/;

/** A new channel from one text, as `POST /channels` takes it. */
export type DetectedChannel = { type: string; name: string } & (
    { address: string } | { url: string } | { routing_key: string }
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
 * Finds the channel type of an email address, a webhook URL or a PagerDuty
 * integration key, or null for another text. The name never has a secret part
 * of the value. The server checks the value.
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

        if (/^https:\/\/chat\.googleapis\.com\/v1\/spaces\//i.test(value)) {
            return { type: 'google_chat', name: 'Google Chat', url: value };
        }

        if (!URL.canParse(value)) {
            return null;
        }

        const { protocol, hostname, host } = new URL(value);

        return protocol === 'https:' && TEAMS_HOST.test(hostname)
            ? { type: 'teams', name: 'Microsoft Teams', url: value }
            : { type: 'webhook', name: host, url: value };
    }

    if (PAGERDUTY_KEY.test(value)) {
        return { type: 'pagerduty', name: 'PagerDuty', routing_key: value };
    }

    return /^[^\s@/]+@[^\s@/]+$/.test(value)
        ? { type: 'email', name: value, address: value }
        : null;
}
