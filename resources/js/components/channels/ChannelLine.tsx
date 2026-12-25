import type { ReactNode } from 'react';

import { Badge } from '@/components/ui/badge';
import { channelTypeLabel } from '@/lib/channels';
import type { ProjectChannel } from '@/types/channels';

/** One channel of a short list: the name, the type, the target, an action. */
export function ChannelLine({
    channel,
    note,
    action,
}: {
    channel: ProjectChannel;
    note?: string;
    action?: ReactNode;
}) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium wrap-anywhere sm:text-sm">
                        {channel.name}
                    </span>
                    <Badge variant="secondary">
                        {channelTypeLabel(channel.type)}
                    </Badge>
                </div>
                {/* The target is plain text, never a link. */}
                {channel.target !== channel.name && (
                    <p className="font-mono text-[0.8125rem] break-all text-body">
                        {channel.target}
                    </p>
                )}
                {note && (
                    <p className="wrap-anywhere text-muted-foreground sm:text-sm">
                        {note}
                    </p>
                )}
            </div>
            {action}
        </div>
    );
}
