import type { ReactNode } from 'react';
import { useId, useRef, useState } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { Time } from '@/components/common/Time';
import { ShowAll, useIsCut } from '@/components/issues/detail/LongText';
import { LevelBadge } from '@/components/issues/LevelBadge';
import { isRegression, Regression } from '@/components/issues/Regression';
import { StatusBadge } from '@/components/issues/StatusBadge';
import { formatNumber } from '@/lib/format';
import { cameBackText } from '@/lib/issue-state';
import { issueMessage, issueOrigin, issueOriginTitle } from '@/lib/issue-title';
import { cn } from '@/lib/utils';
import type { IssueSummary, MuteEnded } from '@/types/issues';

type IssueHeaderProps = {
    issue: IssueSummary;
    /** False when the event has no exception. Then the title is a message. */
    exception?: boolean;
    /** The full URL of the issue at the event on the page. */
    link: string;
    /** The tickets of the issue. */
    tickets?: ReactNode;
    /** The issue actions. Read-only members get a note in their place. */
    actions?: ReactNode;
};

/** The end of the mute, after the "Muted" badge. */
function MuteEnd({ issue }: { issue: IssueSummary }) {
    if (issue.muted_until) {
        return (
            <span className="text-sm text-muted-foreground">
                until <Time value={issue.muted_until} format="local" />
            </span>
        );
    }

    const count = formatNumber(issue.mute_count ?? 0);

    if (issue.mute_condition === 'worse') {
        return (
            <span className="text-sm text-muted-foreground">
                until it gets worse: {count} events in one hour
            </span>
        );
    }

    if (issue.mute_condition === 'events') {
        return (
            <span className="text-sm text-muted-foreground">
                until {count} more {issue.mute_count === 1 ? 'event' : 'events'}{' '}
                ({formatNumber(issue.mute_progress ?? 0)} until now)
            </span>
        );
    }

    return (
        <span className="text-sm text-muted-foreground">
            until you unmute it
        </span>
    );
}

/** Why the muted issue came back by itself. */
function CameBack({ ended }: { ended: MuteEnded }) {
    return (
        <p className="text-sm text-body">
            {ended.muted_at && (
                <>
                    Muted on <Time value={ended.muted_at} format="local" />
                    .{' '}
                </>
            )}
            {cameBackText(ended)}
        </p>
    );
}

/**
 * The message (the one h1), then the class and the place of the error. The
 * short id, the level, the status and the tickets are above them. The
 * actions are last in the DOM, so on a phone they come after the title. On
 * a wide screen they are next to the short id. The title and the culprit
 * are event data, so they render as text.
 */
export function IssueHeader({
    issue,
    exception = true,
    link,
    tickets,
    actions,
}: IssueHeaderProps) {
    const id = useId();
    const [open, setOpen] = useState(false);
    const message = issueMessage(issue.title, exception);
    const origin = issueOrigin(issue, exception);
    const heading = useRef<HTMLHeadingElement>(null);
    const cut = useIsCut(heading, message, open);
    const regression = isRegression(issue);

    return (
        <div className="flex flex-col gap-3 lg:grid lg:grid-cols-[minmax(0,1fr)_auto] lg:gap-x-6 lg:gap-y-2">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <span className="flex items-center">
                    <span className="font-mono text-sm text-muted-foreground">
                        {issue.short_id}
                    </span>
                    <CopyButton
                        value={issue.short_id}
                        label="Copy the short id"
                    />
                </span>
                {/* A regression says more than the level, so it is first. */}
                {regression && <Regression issue={issue} />}
                <LevelBadge level={issue.level} />
                {!regression && (
                    <StatusBadge
                        status={issue.status}
                        resolvedInRelease={issue.resolved_in_release}
                        resolvedInNextRelease={issue.resolved_in_next_release}
                    />
                )}
                {issue.status === 'muted' && <MuteEnd issue={issue} />}
                {tickets}
            </div>
            <div className="flex min-w-0 flex-col items-start gap-1 lg:col-span-2 lg:row-start-2">
                <div className="flex max-w-full items-start gap-1">
                    <h1
                        ref={heading}
                        id={id}
                        title={issue.title}
                        className={cn(
                            'min-w-0 text-lg font-semibold break-words text-foreground sm:text-xl',
                            !open && 'line-clamp-3',
                        )}
                    >
                        {message}
                    </h1>
                    <CopyButton value={link} label="Copy the link" />
                </div>
                {cut && (
                    <ShowAll
                        name="title"
                        open={open}
                        controls={id}
                        onToggle={() => setOpen(!open)}
                    />
                )}
                {origin && (
                    <p
                        title={issueOriginTitle(issue, exception)}
                        className="max-w-full font-mono text-[0.8125rem] break-words text-muted-foreground"
                    >
                        {origin}
                    </p>
                )}
                {issue.mute_ended && <CameBack ended={issue.mute_ended} />}
            </div>
            {actions && (
                <div className="min-w-0 lg:col-start-2 lg:row-start-1">
                    {actions}
                </div>
            )}
        </div>
    );
}
