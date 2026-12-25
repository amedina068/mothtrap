import { Link } from '@inertiajs/react';

import { Banner } from '@/components/common/Banner';
import { Time } from '@/components/common/Time';
import { formatNumber } from '@/lib/format';
import { index as keysIndex } from '@/routes/projects/keys';
import { edit as settingsEdit } from '@/routes/projects/settings';
import type { EventLoss, LossReason } from '@/types/projects';

/** The words of each reason: what happened, and what to do. */
const REASONS: Record<
    LossReason,
    { cause: string; next: string; link?: 'settings' | 'keys' }
> = {
    project_limit: {
        cause: 'over the rate limit of the project',
        next: 'Fix the errors that repeat, or increase the limit.',
        link: 'settings',
    },
    key_limit: {
        cause: 'over the rate limit of a project key',
        next: 'Fix the errors that repeat, or increase the limit of the key.',
        link: 'keys',
    },
    address_limit: {
        cause: 'over the limit of one client address',
        next: 'Find the issue with the most events. If a proxy is in front of the server, set TRUSTED_PROXIES. Without it, all the clients share the address of the proxy.',
    },
    server_busy: {
        cause: 'refused because the server had too much work',
        next: 'Run mothtrap status on the server to see the state of the database and the ingest.',
    },
    too_large: {
        cause: 'too large',
        next: 'Send less context data with each event.',
    },
    invalid: {
        cause: 'not valid',
        next: 'Update the SDK of the app.',
    },
    not_stored: {
        cause: 'not stored, because the server had a fault or the database or the disk refused the data',
        next: 'Run mothtrap doctor on the server, read its log, and make sure that the disk has free space.',
    },
};

const LINKS = {
    settings: { label: 'Open the project settings', route: settingsEdit },
    keys: { label: 'Open the project keys', route: keysIndex },
};

/** `1 event`, `1,240 events`. */
function events(count: number): string {
    return `${formatNumber(count)} ${count === 1 ? 'event' : 'events'}`;
}

type LossNoticeProps = {
    projectId: number;
    losses: EventLoss[];
    /** Only an admin or an owner can change a limit. */
    canManage: boolean;
};

/**
 * Says that the server lost events of the project in the last 24 hours, why,
 * and what to do. With no loss, it shows nothing. A lasting condition is a
 * polite status.
 */
export function LossNotice({ projectId, losses, canManage }: LossNoticeProps) {
    if (losses.length === 0) {
        return null;
    }

    const total = losses.reduce((sum, loss) => sum + loss.count, 0);
    const lastAt = losses
        .map((loss) => loss.last_at)
        .reduce((last, at) => (at > last ? at : last));
    const needsAdmin =
        !canManage && losses.some((loss) => REASONS[loss.reason].link);

    return (
        <Banner
            variant="warning"
            role="status"
            title={`Mothtrap refused at least ${events(total)} in the last 24 hours.`}
        >
            <div className="flex flex-col gap-2">
                <ul className="flex flex-col gap-2">
                    {losses.map(({ reason, count }) => {
                        const { cause, next, link } = REASONS[reason];
                        const target = link && canManage && LINKS[link];

                        return (
                            <li key={reason}>
                                <span className="font-medium tabular-nums">
                                    {events(count)}
                                </span>{' '}
                                {count === 1 ? 'was' : 'were'} {cause}. {next}
                                {target && (
                                    <>
                                        {' '}
                                        <Link
                                            href={target.route(projectId)}
                                            className="font-medium underline underline-offset-4"
                                        >
                                            {target.label}
                                        </Link>
                                    </>
                                )}
                            </li>
                        );
                    })}
                </ul>
                <p className="text-muted-foreground">
                    {/* A local time does not change, so the status is quiet. */}
                    The last one came at <Time value={lastAt} format="local" />.
                    The real number can be higher, because an SDK drops events
                    while it waits after a refusal. An SDK can also send a
                    refused event again, so some of these events can be in the
                    list.
                    {needsAdmin && ' Ask an admin to change a limit.'}
                </p>
            </div>
        </Banner>
    );
}
