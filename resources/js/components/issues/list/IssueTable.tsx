import { Link } from '@inertiajs/react';
import { Fragment } from 'react';

import { EmptyState } from '@/components/common/EmptyState';
import { Time } from '@/components/common/Time';
import { LevelBadge } from '@/components/issues/LevelBadge';
import { Sparkline } from '@/components/issues/Sparkline';
import { StatusBadge } from '@/components/issues/StatusBadge';
import { Button } from '@/components/ui/button';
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
import type { IssueFilters, IssueSort } from '@/lib/issue-filters';
import { issueFiltersHref, withPage } from '@/lib/issue-filters';
import { cn } from '@/lib/utils';
import { firstEvent } from '@/routes/projects';
import {
    show as issueShow,
    index as issuesIndex,
} from '@/routes/projects/issues';
import type { IssueRow, IssueStatus } from '@/types/issues';

export type StatusCounts = Record<IssueStatus, number>;

const STATUS_NAMES: Record<IssueFilters['status'], string> = {
    unresolved: 'Unresolved',
    resolved: 'Resolved',
    muted: 'Muted',
    all: 'All',
};

const SORT_NAMES: Record<IssueSort, string> = {
    last_seen: 'last seen',
    first_seen: 'first seen',
    events: 'events',
    users: 'users',
};

// Below 1024 px only the issue and the last seen columns show. The other
// values move under the title.
const WIDE = 'hidden lg:table-cell';

function sortState(filters: IssueFilters, sort: IssueSort) {
    return filters.sort === sort ? ('descending' as const) : undefined;
}

/**
 * A class name such as `App\Http\Client\ConnectionException` has no space.
 * Without a break point, the line breaks inside a word. So a break point
 * goes after each `\`, `/` and `::`. The title stays text.
 */
function withBreakPoints(text: string) {
    return text.split(/(?<=\\|\/|::)/).map((part, index) => (
        <Fragment key={index}>
            {index > 0 && <wbr />}
            {part}
        </Fragment>
    ));
}

function plural(count: number, word: string): string {
    return `${formatCount(count)} ${word}${count === 1 ? '' : 's'}`;
}

type IssueTableProps = {
    projectId: number;
    issues: IssueRow[];
    filters: IssueFilters;
    /** True while a new list loads. The old rows stay. */
    busy?: boolean;
};

/**
 * One page of issues. The title links to the issue. The last seen time is a
 * tab stop of its own, outside the link, so each row has two tab stops.
 */
export function IssueTable({
    projectId,
    issues,
    filters,
    busy = false,
}: IssueTableProps) {
    return (
        <Table aria-busy={busy} className="table-fixed">
            <TableCaption className="sr-only">
                {`${STATUS_NAMES[filters.status]} issues, sorted by ${SORT_NAMES[filters.sort]}`}
            </TableCaption>
            <TableHeader>
                <TableRow>
                    <TableHead>Issue</TableHead>
                    <TableHead className={cn(WIDE, 'w-32')}>24 hours</TableHead>
                    <TableHead
                        aria-sort={sortState(filters, 'events')}
                        className={cn(WIDE, 'w-20 text-right')}
                    >
                        Events
                    </TableHead>
                    <TableHead
                        aria-sort={sortState(filters, 'users')}
                        className={cn(WIDE, 'w-20 text-right')}
                    >
                        Users
                    </TableHead>
                    <TableHead
                        aria-sort={sortState(filters, 'last_seen')}
                        className="w-24 sm:w-28"
                    >
                        Last seen
                    </TableHead>
                    <TableHead className={cn(WIDE, 'w-36')}>Assignee</TableHead>
                </TableRow>
            </TableHeader>
            <TableBody>
                {issues.map((issue) => (
                    <IssueTableRow
                        key={issue.id}
                        projectId={projectId}
                        issue={issue}
                        showStatus={filters.status === 'all'}
                    />
                ))}
            </TableBody>
        </Table>
    );
}

function IssueTableRow({
    projectId,
    issue,
    showStatus,
}: {
    projectId: number;
    issue: IssueRow;
    showStatus: boolean;
}) {
    const regression = issue.status === 'unresolved' && issue.is_regression;

    return (
        <TableRow className="has-[a:focus-visible]:bg-muted/60">
            <TableCell className="py-3 whitespace-normal">
                <Link
                    href={issueShow({ project: projectId, issue: issue.id })}
                    title={issue.title}
                    className="line-clamp-2 rounded-sm font-medium break-words text-foreground underline-offset-2 focus-ring hover:underline"
                >
                    {withBreakPoints(issue.title)}
                </Link>
                <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                    <LevelBadge level={issue.level} />
                    {(showStatus || regression) && (
                        <StatusBadge
                            status={issue.status}
                            regression={issue.is_regression}
                        />
                    )}
                    {issue.culprit && (
                        <span
                            title={issue.culprit}
                            className="max-w-full min-w-0 truncate font-mono text-xs text-muted-foreground"
                        >
                            {issue.culprit}
                        </span>
                    )}
                </div>
                <p className="mt-1.5 flex flex-wrap gap-x-3 font-mono text-xs text-muted-foreground tabular-nums lg:hidden">
                    <span>{plural(issue.times_seen, 'event')}</span>
                    <span>{plural(issue.users_seen, 'user')}</span>
                    {issue.assignee && (
                        <span className="min-w-0 truncate font-sans">
                            {issue.assignee.name}
                        </span>
                    )}
                </p>
            </TableCell>
            <TableCell className={WIDE}>
                <Sparkline values={issue.sparkline} width={104} height={24} />
            </TableCell>
            <TableCell
                className={cn(WIDE, 'text-right font-mono text-foreground')}
            >
                {formatCount(issue.times_seen)}
            </TableCell>
            <TableCell className={cn(WIDE, 'text-right font-mono')}>
                {formatCount(issue.users_seen)}
            </TableCell>
            <TableCell>
                <Time
                    value={issue.last_seen}
                    className="text-xs text-muted-foreground"
                />
            </TableCell>
            <TableCell className={WIDE}>
                {issue.assignee ? (
                    <span
                        title={issue.assignee.name}
                        className="block truncate"
                    >
                        {issue.assignee.name}
                    </span>
                ) : (
                    <span className="text-muted-foreground">Nobody</span>
                )}
            </TableCell>
        </TableRow>
    );
}

function hasFilters(filters: IssueFilters): boolean {
    return Boolean(
        filters.level ||
        filters.environment ||
        filters.release ||
        filters.query ||
        filters.tags.length > 0,
    );
}

function emptyTitle(filters: IssueFilters): string {
    return filters.status === 'all'
        ? 'No issues.'
        : `No ${STATUS_NAMES[filters.status].toLowerCase()} issues.`;
}

type IssueListEmptyProps = {
    projectId: number;
    filters: IssueFilters;
    /** Undefined when the counts did not load. */
    counts: StatusCounts | undefined;
    onClearFilters: () => void;
};

/** The empty list: no match, a page past the end, or no issue yet. */
export function IssueListEmpty({
    projectId,
    filters,
    counts,
    onClearFilters,
}: IssueListEmptyProps) {
    if (hasFilters(filters)) {
        return (
            <EmptyState
                variant="no-results"
                title="No issue matches these filters."
                description="Change the search or the filters to see more issues."
                onClearFilters={onClearFilters}
            />
        );
    }

    if (filters.page > 1) {
        return (
            <EmptyState
                title="This page has no issues."
                action={
                    <Button variant="outline" asChild>
                        <Link
                            href={issueFiltersHref(
                                issuesIndex(projectId).url,
                                withPage(filters, 1),
                            )}
                        >
                            Go to the first page
                        </Link>
                    </Button>
                }
            />
        );
    }

    if (counts === undefined) {
        // Without the counts, the page cannot tell a new project from an
        // empty tab. So it names only the tab.
        return <EmptyState title={emptyTitle(filters)} />;
    }

    const total = counts.unresolved + counts.resolved + counts.muted;

    if (total === 0) {
        return (
            <EmptyState
                title="No errors yet."
                description="Send an error from your app with the Sentry DSN or the Rollbar token of this project."
                action={
                    <Button asChild>
                        <Link href={firstEvent(projectId)}>
                            Open the setup guide
                        </Link>
                    </Button>
                }
            />
        );
    }

    if (filters.status === 'unresolved') {
        return (
            <EmptyState
                title="No unresolved issues."
                description="Each issue of this project is resolved or muted. A new error shows here within seconds."
            />
        );
    }

    return <EmptyState title={emptyTitle(filters)} />;
}
