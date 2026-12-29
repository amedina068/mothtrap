import { Link, usePage } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import { Time } from '@/components/common/Time';
import { channelProblem } from '@/lib/channels';
import { index as channelsIndex } from '@/routes/channels';
import type { AlertChannel, AlertRule } from '@/types/alerts';

type FailedSendsProps = {
    projectId: number;
    rules: AlertRule[];
    channels: AlertChannel[];
};

/** Why the last send failed, and when. */
function Cause({ channel }: { channel: AlertChannel }) {
    return (
        <>
            {channel.last_error}{' '}
            {channel.last_error_at && (
                <Time
                    value={channel.last_error_at}
                    className="text-xs text-muted-foreground"
                />
            )}
        </>
    );
}

/**
 * The channels of the active rules whose last send failed. The server clears
 * the error when a send works, so the banner goes away. If the server sends no
 * email, `MailLoggingBanner` gives the cause of each email channel.
 */
export function FailedSends({ projectId, rules, channels }: FailedSendsProps) {
    const { mail_health: mailHealth, workspace } = usePage().props;
    const used = new Set(
        rules.flatMap((rule) => (rule.is_active ? rule.channel_ids : [])),
    );
    const failed = channels.filter(
        (channel) =>
            used.has(channel.id) &&
            channelProblem(channel, mailHealth) === 'failed',
    );

    if (failed.length === 0) {
        return null;
    }

    // The page of the channels shows one organization. The project of a user
    // with two organizations can be in the other one.
    const ownChannels = workspace?.projects.some(({ id }) => id === projectId);

    return (
        <Banner
            variant="destructive"
            role="status"
            title={
                failed.length === 1
                    ? `The last send to ${failed[0].name} failed.`
                    : `The last send to ${failed.length} channels failed.`
            }
            action={
                ownChannels && (
                    <Link
                        href={channelsIndex()}
                        className="shrink-0 self-start rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring sm:text-sm"
                    >
                        Open the channels
                    </Link>
                )
            }
        >
            {failed.length === 1 ? (
                <p className="wrap-anywhere">
                    <Cause channel={failed[0]} />
                </p>
            ) : (
                <ul className="flex flex-col gap-1">
                    {failed.map((channel) => (
                        <li key={channel.id} className="wrap-anywhere">
                            <span className="font-medium">{channel.name}:</span>{' '}
                            <Cause channel={channel} />
                        </li>
                    ))}
                </ul>
            )}
        </Banner>
    );
}
