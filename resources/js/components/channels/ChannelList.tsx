import type { LucideIcon } from 'lucide-react';
import { Mail, MessageSquare, Webhook } from 'lucide-react';
import type { ReactNode } from 'react';

import { Time } from '@/components/common/Time';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';

/**
 * A channel as the server sends it. `target` has no secret part. A secret
 * value in `editable` is always null, and `set` tells if a value is stored.
 * `editable` is null for a user who cannot manage the channels.
 */
export type Channel = {
    id: number;
    type: string;
    name: string;
    is_active: boolean;
    target: string;
    editable: Record<string, { value: string | null; set: boolean }> | null;
    last_error: string | null;
    last_error_at: string | null;
    rules_count: number;
};

/** One input of a channel type, from `fields()` of its sender. */
export type ChannelField = {
    name: string;
    label: string;
    input: string;
    secret: boolean;
    placeholder: string | null;
};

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
    webhook: {
        label: 'Webhook',
        icon: Webhook,
        hint: 'A signed JSON POST to your URL. Check the X-Rustybar-Signature header with the signing secret.',
    },
};

export function channelTypeLabel(type: string): string {
    return CHANNEL_TYPES[type]?.label ?? type;
}

type ChannelListProps = {
    channels: Channel[];
    canManage: boolean;
    onEdit: (channel: Channel) => void;
    onDelete: (channel: Channel) => void;
    /** More buttons for each channel, before Edit. */
    actions?: (channel: Channel) => ReactNode;
};

// QA-mobile-2: the channel buttons are 44 px high on a touch screen.
const BUTTON_CLASS = 'pointer-coarse:h-11';

export function ChannelList({
    channels,
    canManage,
    onEdit,
    onDelete,
    actions,
}: ChannelListProps) {
    return (
        <ul className="flex flex-col gap-4">
            {channels.map((channel) => {
                const Icon = CHANNEL_TYPES[channel.type]?.icon ?? Webhook;

                return (
                    <li
                        key={channel.id}
                        className="flex flex-col gap-4 rounded-xl bg-card p-5 text-card-foreground shadow-sm ring-1 ring-edge"
                    >
                        <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                            <div className="flex min-w-0 gap-3">
                                <span className="flex size-9 shrink-0 items-center justify-center rounded-md bg-muted text-muted-foreground">
                                    <Icon aria-hidden className="size-4" />
                                </span>
                                <div className="flex min-w-0 flex-col gap-1">
                                    <div className="flex flex-wrap items-center gap-2">
                                        <h2 className="text-base font-semibold break-words">
                                            {channel.name}
                                        </h2>
                                        <Badge variant="secondary">
                                            {channelTypeLabel(channel.type)}
                                        </Badge>
                                        {!channel.is_active && (
                                            <Badge variant="warning">
                                                Paused
                                            </Badge>
                                        )}
                                    </div>
                                    {/* The target is plain text, never a link. */}
                                    <p className="font-mono text-[0.8125rem] break-all text-body">
                                        {channel.target}
                                    </p>
                                    <p className="text-sm text-muted-foreground">
                                        {channel.rules_count === 1
                                            ? '1 alert rule sends here.'
                                            : `${channel.rules_count} alert rules send here.`}
                                    </p>
                                </div>
                            </div>
                            {canManage && (
                                <div className="flex shrink-0 flex-wrap gap-2">
                                    {actions?.(channel)}
                                    <Button
                                        size="sm"
                                        variant="outline"
                                        className={BUTTON_CLASS}
                                        onClick={() => onEdit(channel)}
                                    >
                                        Edit{' '}
                                        <span className="sr-only">
                                            {channel.name}
                                        </span>
                                    </Button>
                                    <Button
                                        size="sm"
                                        variant="ghost"
                                        className={`${BUTTON_CLASS} text-destructive`}
                                        onClick={() => onDelete(channel)}
                                    >
                                        Delete{' '}
                                        <span className="sr-only">
                                            {channel.name}
                                        </span>
                                    </Button>
                                </div>
                            )}
                        </div>
                        {channel.last_error && (
                            <div className="flex flex-col gap-1 rounded-lg bg-destructive/10 px-3 py-2 text-sm">
                                <p className="font-medium text-destructive">
                                    The last send failed{' '}
                                    <Time
                                        value={channel.last_error_at}
                                        className="text-destructive"
                                    />
                                    .
                                </p>
                                <p className="font-mono text-[0.8125rem] break-words text-foreground">
                                    {channel.last_error}
                                </p>
                            </div>
                        )}
                    </li>
                );
            })}
        </ul>
    );
}
