import { BellOff, CircleCheck, CircleDot, RotateCcw } from 'lucide-react';

import { Badge } from '@/components/ui/badge';
import { formatTime } from '@/lib/format';
import { shortRelease } from '@/lib/release';
import type { IssueStatus } from '@/types/issues';

type StatusBadgeProps = {
    status: IssueStatus;
    /**
     * The issue came back after a resolve. While the issue is unresolved,
     * one "Regression" badge shows in place of "Unresolved".
     */
    regression?: boolean;
    resolvedInRelease?: string | null;
    /**
     * The issue was resolved in the next release. Then resolvedInRelease
     * is the latest release at the resolve, not the release of the fix.
     */
    resolvedInNextRelease?: boolean;
    mutedUntil?: string | null;
};

export function StatusBadge({
    status,
    regression = false,
    resolvedInRelease = null,
    resolvedInNextRelease = false,
    mutedUntil = null,
}: StatusBadgeProps) {
    return (
        <span className="inline-flex max-w-full flex-wrap items-center gap-1.5">
            {status === 'resolved' && (
                <Badge variant="success" className="max-w-full inset-ring-0">
                    <CircleCheck aria-hidden="true" />
                    {resolvedInRelease ? (
                        <>
                            {resolvedInNextRelease
                                ? 'Resolved in the next release after'
                                : 'Resolved in'}{' '}
                            <span
                                title={resolvedInRelease}
                                className="min-w-0 truncate font-mono"
                            >
                                {shortRelease(resolvedInRelease)}
                            </span>
                        </>
                    ) : (
                        'Resolved'
                    )}
                </Badge>
            )}
            {status === 'muted' && (
                <Badge variant="secondary">
                    <BellOff aria-hidden="true" />
                    {mutedUntil ? (
                        <>
                            Muted until{' '}
                            <time dateTime={mutedUntil} className="font-mono">
                                {formatTime(mutedUntil, 'utc')}
                            </time>
                        </>
                    ) : (
                        'Muted'
                    )}
                </Badge>
            )}
            {status === 'unresolved' && !regression && (
                <Badge variant="outline">
                    <CircleDot aria-hidden="true" />
                    Unresolved
                </Badge>
            )}
            {status === 'unresolved' && regression && (
                // The one inverted badge. No level and no other state has
                // it, so a regression does not look like the level "error".
                <Badge className="bg-foreground text-background">
                    <RotateCcw aria-hidden="true" />
                    Regression
                </Badge>
            )}
        </span>
    );
}
