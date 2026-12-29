import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Time } from '@/components/common/Time';
import { ReleaseName } from '@/components/issues/ReleaseName';
import { Button } from '@/components/ui/button';
import type { LivePoll } from '@/hooks/use-live-poll';
import { formatNumber } from '@/lib/format';
import { edit as settingsEdit } from '@/routes/projects/settings';
import type { IssueCounts, IssueSummary } from '@/types/issues';

type IssueFactsProps = {
    issue: IssueSummary;
    /** The newest counts: from the poll, or from the issue. */
    counts: IssueCounts;
    live: LivePoll;
};

function Fact({
    label,
    live = false,
    children,
}: {
    label: string;
    /** Announce a change of the value in the polite live region. */
    live?: boolean;
    children: ReactNode;
}) {
    return (
        <div
            aria-live={live ? 'polite' : undefined}
            aria-atomic={live ? true : undefined}
            className="flex min-w-0 flex-col gap-1"
        >
            <dt className="text-sm text-muted-foreground">{label}</dt>
            <dd className="flex min-w-0 flex-col items-start gap-0.5 font-mono font-semibold text-foreground tabular-nums">
                {children}
            </dd>
        </div>
    );
}

function Release({ value }: { value: string | null }) {
    return value ? (
        <span className="max-w-full text-sm font-normal text-muted-foreground">
            <ReleaseName value={value} />
        </span>
    ) : null;
}

/**
 * The numbers of the issue in one line, for a screen with no right column:
 * there the full facts come after the event. A screen reader reads the line
 * at each width, because the full facts are last in the DOM order.
 */
export function IssueNumbers({
    issue,
    counts,
}: Pick<IssueFactsProps, 'issue' | 'counts'>) {
    const { times_seen: events, users_seen: users } = counts;

    return (
        <p className="text-sm text-muted-foreground tabular-nums xl:sr-only">
            {formatNumber(events)} {events === 1 ? 'event' : 'events'} ·{' '}
            {counts.times_sampled > 0 && 'at least '}
            {formatNumber(users)} {users === 1 ? 'user' : 'users'} · first seen{' '}
            <Time plain value={issue.first_seen} />
            {/* On a phone the assignee is in the menu "More actions". */}
            {issue.assignee && (
                <span className="md:hidden">
                    {' '}
                    · assigned to {issue.assignee.name}
                </span>
            )}
        </p>
    );
}

/** Says that some events only count, how many, and where the limit is. */
function SampledNote({
    projectId,
    counts,
}: {
    projectId: number;
    counts: IssueCounts;
}) {
    if (counts.times_sampled <= 0) {
        return null;
    }

    return (
        <p className="text-muted-foreground sm:text-sm">
            This issue is sampled.{' '}
            <span className="font-medium text-foreground tabular-nums">
                {formatNumber(counts.times_sampled)} of{' '}
                {formatNumber(counts.times_seen)}
            </span>{' '}
            events came over the limit for each issue. They count in Events and
            in the chart, but their details are not stored. Users and Tags do
            not include them.{' '}
            <Link
                href={`${settingsEdit(projectId).url}#issue-limit`}
                className="rounded-sm font-medium text-foreground underline underline-offset-4 focus-ring"
            >
                Open the project settings
            </Link>
        </p>
    );
}

/**
 * The counts, the first and last seen times and their releases. The page
 * polls the counts, and a change of a count is announced.
 */
export function IssueFacts({ issue, counts, live }: IssueFactsProps) {
    return (
        <div className="flex flex-col gap-3">
            <dl className="grid grid-cols-2 gap-x-4 gap-y-4 rounded-xl bg-muted/60 p-4 md:grid-cols-4 xl:grid-cols-2">
                <Fact label="Events" live>
                    {formatNumber(counts.times_seen)}
                </Fact>
                <Fact label="Users" live>
                    {counts.times_sampled > 0 && 'at least '}
                    {formatNumber(counts.users_seen)}
                </Fact>
                <Fact label="First seen">
                    <Time value={issue.first_seen} />
                    <Release value={issue.first_release} />
                </Fact>
                <Fact label="Last seen">
                    <Time value={counts.last_seen} />
                    <Release value={issue.last_release} />
                </Fact>
            </dl>
            <SampledNote projectId={issue.project_id} counts={counts} />
            {live.status === 'error' && (
                <div className="flex flex-wrap items-center gap-3">
                    <p
                        role="status"
                        className="text-muted-foreground sm:text-sm"
                    >
                        Live updates paused.
                    </p>
                    <Button variant="outline" size="sm" onClick={live.resume}>
                        Resume updates
                    </Button>
                </div>
            )}
        </div>
    );
}
