import { Link } from '@inertiajs/react';

import { Time } from '@/components/common/Time';
import { LevelBadge } from '@/components/issues/LevelBadge';
import { StatusBadge } from '@/components/issues/StatusBadge';
import {
    Table,
    TableBody,
    TableCaption,
    TableCell,
    TableHead,
    TableHeader,
    TableRow,
} from '@/components/ui/table';
import { formatCount } from '@/lib/format';
import { issueMessage, issueOrigin, issueOriginTitle } from '@/lib/issue-title';
import { cn } from '@/lib/utils';
import { show as issueShow } from '@/routes/projects/issues';
import type { IssueRow } from '@/types/issues';

/** One issue whose first event has the release. */
export type NewIssue = Pick<
    IssueRow,
    | 'id'
    | 'short_id'
    | 'title'
    | 'culprit'
    | 'level'
    | 'status'
    | 'is_regression'
    | 'times_seen'
    | 'last_seen'
>;

type NewIssuesProps = {
    projectId: number;
    /** The new issues with the most events. */
    issues: NewIssue[];
    /** The number of all the new issues. */
    total: number;
};

// Below 640 px, line 3 of the first column has these values.
const WIDE = 'hidden sm:table-cell';

/** The issues that the release started, the most events first. */
export function NewIssues({ projectId, issues, total }: NewIssuesProps) {
    return (
        <section
            aria-labelledby="new-issues-heading"
            className="flex flex-col gap-3"
        >
            <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h2
                    id="new-issues-heading"
                    className="text-base font-semibold text-foreground"
                >
                    New issues
                </h2>
                {total > issues.length && issues.length > 0 && (
                    <p className="text-sm text-muted-foreground">
                        The {issues.length} of {formatCount(total)} with the
                        most events
                    </p>
                )}
            </div>
            {issues.length > 0 ? (
                <Table className="table-fixed">
                    <TableCaption className="sr-only">
                        New issues of the release, the most events first
                    </TableCaption>
                    <TableHeader>
                        <TableRow>
                            <TableHead>Issue</TableHead>
                            <TableHead className={cn(WIDE, 'w-24 text-right')}>
                                Events
                            </TableHead>
                            <TableHead className={cn(WIDE, 'w-28')}>
                                Last seen
                            </TableHead>
                        </TableRow>
                    </TableHeader>
                    <TableBody>
                        {issues.map((issue) => (
                            <NewIssueRow
                                key={issue.id}
                                projectId={projectId}
                                issue={issue}
                            />
                        ))}
                    </TableBody>
                </Table>
            ) : (
                <p className="text-muted-foreground sm:text-sm">
                    No issue started in this release.
                </p>
            )}
        </section>
    );
}

function NewIssueRow({
    projectId,
    issue,
}: {
    projectId: number;
    issue: NewIssue;
}) {
    const origin = issueOrigin(issue);

    return (
        <TableRow className="has-[a:focus-visible]:bg-muted/60">
            <TableCell className="py-2 whitespace-normal">
                <div className="flex min-w-0 flex-col gap-1 text-xs">
                    <Link
                        href={issueShow({
                            project: projectId,
                            issue: issue.id,
                        })}
                        title={issue.title}
                        className="line-clamp-2 self-start rounded-sm text-base font-medium wrap-anywhere text-foreground underline-offset-2 focus-ring hover:underline sm:text-sm"
                    >
                        {issueMessage(issue.title)}
                    </Link>
                    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                        <span className="shrink-0 font-mono text-muted-foreground">
                            {issue.short_id}
                        </span>
                        <LevelBadge level={issue.level} />
                        <StatusBadge
                            status={issue.status}
                            regression={issue.is_regression}
                        />
                        {origin && (
                            <span
                                title={issueOriginTitle(issue)}
                                className="min-w-0 truncate font-mono text-muted-foreground"
                            >
                                {origin}
                            </span>
                        )}
                    </div>
                    <p className="flex flex-wrap gap-x-3 font-mono text-muted-foreground tabular-nums sm:hidden">
                        <span>
                            {formatCount(issue.times_seen)}{' '}
                            {issue.times_seen === 1 ? 'event' : 'events'}
                        </span>
                        <span>
                            <span className="sr-only">Last seen </span>
                            <Time plain value={issue.last_seen} />
                        </span>
                    </p>
                </div>
            </TableCell>
            <TableCell
                className={cn(WIDE, 'text-right font-mono text-foreground')}
            >
                {formatCount(issue.times_seen)}
            </TableCell>
            <TableCell className={WIDE}>
                <Time
                    value={issue.last_seen}
                    className="text-xs text-muted-foreground"
                />
            </TableCell>
        </TableRow>
    );
}
