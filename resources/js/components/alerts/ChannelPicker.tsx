import { Link, usePage } from '@inertiajs/react';

import { CheckboxRow } from '@/components/common/CheckboxRow';
import {
    CHANNEL_PROBLEMS,
    channelProblem,
    channelTypeLabel,
} from '@/lib/channels';
import { cn } from '@/lib/utils';
import { index as channelsIndex } from '@/routes/channels';
import type { AlertChannel } from '@/types/alerts';

type ChannelPickerProps = {
    channels: AlertChannel[];
    selected: number[];
    onChange: (selected: number[]) => void;
    error?: string;
};

const ERROR_ID = 'rule-channels-error';

/**
 * The channels of an alert rule. With no channel in the organization, it
 * links to the channels page.
 */
export function ChannelPicker({
    channels,
    selected,
    onChange,
    error,
}: ChannelPickerProps) {
    const { mail_health: mailHealth } = usePage().props;

    function toggle(id: number, checked: boolean): void {
        onChange(
            checked
                ? [...selected, id]
                : selected.filter((item) => item !== id),
        );
    }

    return (
        <fieldset
            className="flex min-w-0 flex-col gap-1"
            aria-describedby={error ? ERROR_ID : undefined}
        >
            <legend className="mb-1 text-sm font-medium">Channels</legend>
            {channels.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                    No channel yet. A rule sends nothing until it has a channel.{' '}
                    <Link
                        href={channelsIndex()}
                        className="rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring"
                    >
                        Add a channel
                    </Link>
                </p>
            ) : (
                channels.map((channel) => {
                    const problem = channelProblem(channel, mailHealth);

                    return (
                        <CheckboxRow
                            key={channel.id}
                            id={`rule-channel-${channel.id}`}
                            checked={selected.includes(channel.id)}
                            onChange={(checked) => toggle(channel.id, checked)}
                            label={
                                <>
                                    {channel.name}{' '}
                                    <span className="text-muted-foreground">
                                        {channelTypeLabel(channel.type)}
                                    </span>{' '}
                                    {problem && (
                                        <span
                                            className={cn(
                                                'text-muted-foreground',
                                                problem === 'no-email' &&
                                                    'text-warning',
                                                problem === 'failed' &&
                                                    'text-destructive',
                                            )}
                                        >
                                            ({CHANNEL_PROBLEMS[problem]})
                                        </span>
                                    )}
                                </>
                            }
                        />
                    );
                })
            )}
            {error && (
                <p id={ERROR_ID} className="text-sm text-destructive">
                    {error}
                </p>
            )}
        </fieldset>
    );
}
