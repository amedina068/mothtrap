import type { ReactNode } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { Time } from '@/components/common/Time';
import { LevelBadge } from '@/components/issues/LevelBadge';
import { StatusBadge } from '@/components/issues/StatusBadge';
import { formatNumber } from '@/lib/format';
import { cameBackText } from '@/lib/issue-state';
import type { IssueSummary, MuteEnded } from '@/types/issues';

type IssueHeaderProps = {
    issue: IssueSummary;
    /** The full URL of the issue at the event on the page. */
    link: string;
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
                until {count} more events (
                {formatNumber(issue.mute_progress ?? 0)} until now)
            </span>
        );
    }

    return null;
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
 * The short id, the level, the status, the title (the one h1) and the
 * culprit. The title
 * and the culprit are event data, so they render as text.
 */
export function IssueHeader({ issue, link, actions }: IssueHeaderProps) {
    return (
        <div className="flex flex-col gap-4 xl:flex-row xl:items-start xl:justify-between">
            <div className="flex min-w-0 flex-col gap-2">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="flex items-center">
                        <span className="font-mono text-sm text-muted-foreground">
                            {issue.short_id}
                        </span>
                        <CopyButton
                            value={issue.short_id}
                            label="Copy the short id"
                        />
                    </span>
                    <LevelBadge level={issue.level} />
                    <StatusBadge
                        status={issue.status}
                        regression={issue.is_regression}
                        resolvedInRelease={issue.resolved_in_release}
                        resolvedInNextRelease={issue.resolved_in_next_release}
                    />
                    {issue.status === 'muted' && <MuteEnd issue={issue} />}
                </div>
                <div className="flex items-start gap-1">
                    <h1 className="min-w-0 text-xl font-semibold break-words text-foreground">
                        {issue.title}
                    </h1>
                    <CopyButton value={link} label="Copy the link" />
                </div>
                {issue.mute_ended && <CameBack ended={issue.mute_ended} />}
                {issue.culprit && (
                    <p className="font-mono text-[0.8125rem] break-words text-muted-foreground">
                        {issue.culprit}
                    </p>
                )}
            </div>
            {actions}
        </div>
    );
}
