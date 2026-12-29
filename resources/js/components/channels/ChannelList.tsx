import { Webhook } from 'lucide-react';
import type { ReactNode } from 'react';

import { Time } from '@/components/common/Time';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    CHANNEL_BUTTON_CLASS,
    CHANNEL_TYPES,
    channelTypeLabel,
} from '@/lib/channels';
import type { Channel } from '@/types/channels';

type ChannelListProps = {
    channels: Channel[];
    canManage: boolean;
    onEdit: (channel: Channel) => void;
    onDelete: (channel: Channel) => void;
    /** More buttons for each channel, before Edit. */
    actions?: (channel: Channel) => ReactNode;
};

/** Which part of the alert rules that the user can see sends to the channel. */
function rulesText({
    rules_count: count,
    other_rules_count: others,
}: Channel): string {
    if (count === 0) {
        return 'No alert rule sends here.';
    }

    if (others === 0) {
        return 'All the alert rules send here.';
    }

    return `${count} of ${count + others} alert rules ${count === 1 ? 'sends' : 'send'} here.`;
}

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
                                        <h2 className="text-base font-semibold wrap-anywhere">
                                            {channel.name}
                                        </h2>
                                        <Badge variant="secondary">
                                            {channelTypeLabel(channel.type)}
                                        </Badge>
                                        {!channel.is_active && (
                                            <Badge
                                                variant="warning"
                                                className="inset-ring-0"
                                            >
                                                Paused
                                            </Badge>
                                        )}
                                    </div>
                                    {/* The target is plain text, never a link. */}
                                    <p className="font-mono text-[0.8125rem] break-all text-body">
                                        {channel.target}
                                    </p>
                                    <p className="text-sm text-muted-foreground">
                                        {rulesText(channel)}
                                    </p>
                                </div>
                            </div>
                            {canManage && (
                                <div className="flex shrink-0 flex-wrap gap-2">
                                    {actions?.(channel)}
                                    <Button
                                        size="sm"
                                        variant="ghost"
                                        className={CHANNEL_BUTTON_CLASS}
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
                                        className={`${CHANNEL_BUTTON_CLASS} text-destructive`}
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
