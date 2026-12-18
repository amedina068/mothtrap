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
