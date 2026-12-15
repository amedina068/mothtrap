import { BellOff, CircleCheck, CircleDot, RotateCcw } from 'lucide-react';

import { Badge } from '@/components/ui/badge';
import { formatTime } from '@/lib/format';
import type { IssueStatus } from '@/types/issues';

type StatusBadgeProps = {
    status: IssueStatus;
    /**
     * The issue came back after a resolve. While the issue is unresolved,
     * one "Regression" badge shows in place of "Unresolved".
     */
    regression?: boolean;
    resolvedInRelease?: string | null;
    mutedUntil?: string | null;
};

export function StatusBadge({
    status,
    regression = false,
    resolvedInRelease = null,
    mutedUntil = null,
}: StatusBadgeProps) {
    return (
        <span className="inline-flex max-w-full flex-wrap items-center gap-1.5">
            {status === 'resolved' && (
                <Badge variant="success" className="max-w-full">
                    <CircleCheck aria-hidden="true" />
                    {resolvedInRelease ? (
                        <>
                            Resolved in{' '}
                            <span
                                title={resolvedInRelease}
                                className="min-w-0 truncate font-mono"
                            >
                                {resolvedInRelease}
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
                <Badge variant="destructive">
                    <RotateCcw aria-hidden="true" />
                    Regression
                </Badge>
            )}
        </span>
    );
}
