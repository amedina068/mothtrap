import type { ReactNode } from 'react';

import { Time } from '@/components/common/Time';
import { Button } from '@/components/ui/button';
import type { LivePoll } from '@/hooks/useLivePoll';
import { formatNumber } from '@/lib/format';
import type { IssueSummary } from '@/types/issues';

/** The `counts` prop that the page polls. */
export type IssueCounts = Pick<
    IssueSummary,
    'times_seen' | 'users_seen' | 'last_seen'
>;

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
            className="flex min-w-0 flex-col gap-1 rounded-xl bg-card px-4 py-3 shadow-sm ring-1 ring-edge"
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
        <span className="max-w-full text-sm font-normal break-words text-muted-foreground">
            {value}
        </span>
    ) : null;
}

/**
 * The counts, the first and last seen times and their releases. The page
 * polls the counts, and a change of a count is announced.
 */
export function IssueFacts({ issue, counts, live }: IssueFactsProps) {
    return (
        <div className="flex flex-col gap-3">
            <dl className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <Fact label="Events" live>
                    {formatNumber(counts.times_seen)}
                </Fact>
                <Fact label="Users" live>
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
