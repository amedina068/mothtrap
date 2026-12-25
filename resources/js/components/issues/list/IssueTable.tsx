import { Link } from '@inertiajs/react';
import { Fragment, type ComponentProps } from 'react';

import { Time } from '@/components/common/Time';
import { LevelBadge } from '@/components/issues/LevelBadge';
import { ISSUE_LINK_ATTRIBUTE } from '@/components/issues/list/rowFocus';
import { Sparkline } from '@/components/issues/Sparkline';
import { StatusBadge } from '@/components/issues/StatusBadge';
import { Checkbox } from '@/components/ui/checkbox';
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
import { ISSUE_SORT_LABELS, ISSUE_STATUS_LABELS } from '@/lib/issue-filters';
import {
    breakParts,
    issueMessage,
    issueOrigin,
    issueOriginTitle,
    shortOrigin,
} from '@/lib/issue-title';
import { cn } from '@/lib/utils';
import { show as issueShow } from '@/routes/projects/issues';
import type { IssueRow } from '@/types/issues';

// Below 1280 px these values move under the title. The title has no chart
// under it, so the chart keeps its column from 1024 px.
const WIDE = 'hidden xl:table-cell';
const CHART = 'hidden lg:table-cell';

const MIXED =
    "grid place-content-center data-[state=indeterminate]:border-primary data-[state=indeterminate]:bg-primary data-[state=indeterminate]:text-primary-foreground data-[state=indeterminate]:after:h-0.5 data-[state=indeterminate]:after:w-2 data-[state=indeterminate]:after:rounded-full data-[state=indeterminate]:after:bg-current data-[state=indeterminate]:after:content-[''] data-[state=indeterminate]:[&_svg]:hidden";

function sortState(filters: IssueFilters, sort: IssueSort) {
    return filters.sort === sort ? ('descending' as const) : undefined;
}

/**
 * A class name such as `App\Http\Client\ConnectionException` has no space.
 * Without a break point, the line breaks inside a word. The title stays text.
 */
function withBreakPoints(text: string) {
    return breakParts(text).map((part, index) => (
        <Fragment key={index}>
            {index > 0 && <wbr />}
            {part}
        </Fragment>
    ));
}

/** The characters in one row of the title column on a phone of 360 px. */
const PHONE_COLUMNS = 22;

function plural(count: number, word: string): string {
    return `${formatCount(count)} ${word}${count === 1 ? '' : 's'}`;
}

/** The checkboxes of the rows. Without it, the table has no checkboxes. */
export type TableSelection = {
    selected: ReadonlySet<number>;
    onToggle: (id: number, on: boolean) => void;
    onToggleAll: (on: boolean) => void;
};

type IssueTableProps = {
    projectId: number;
    issues: IssueRow[];
    filters: IssueFilters;
    /** True while a new list loads. The old rows stay. */
    busy?: boolean;
    selection?: TableSelection;
};

/** The id of the checkbox that selects all issues of the page. */
export const SELECT_ALL_ID = 'select-all-issues';

/** The id of the checkbox of an issue, so the page can focus the row. */
export function selectIssueId(id: number): string {
    return `select-issue-${id}`;
}

/**
 * A checkbox in a cell. On a touch screen the label around it is a 44 px
 * target (QA-mobile-2). A click on the label toggles the checkbox.
 */
function CheckboxCell({
    as: Cell,
    id,
    ...props
}: ComponentProps<typeof Checkbox> & {
    as: typeof TableHead | typeof TableCell;
    id: string;
}) {
    return (
        <Cell className="w-10 p-0 pointer-coarse:w-11">
            <label
                htmlFor={id}
                className="flex size-10 cursor-pointer items-center justify-center pointer-coarse:size-11"
            >
                <Checkbox id={id} {...props} />
            </label>
        </Cell>
    );
}

/**
 * One page of issues. Line 1 is the message and links to the issue. Line 2
 * is the class and the place of the error. The last seen time is a
 * tab stop of its own, outside the link, so each row has two tab stops.
 */
export function IssueTable({
    projectId,
    issues,
    filters,
    busy = false,
    selection,
}: IssueTableProps) {
    const count = selection?.selected.size ?? 0;

    return (
        <Table aria-busy={busy} className="table-fixed">
            <TableCaption className="sr-only">
                {`${ISSUE_STATUS_LABELS[filters.status]} issues, sorted by ${ISSUE_SORT_LABELS[filters.sort].toLowerCase()}`}
            </TableCaption>
            <TableHeader>
                <TableRow>
                    {selection && (
                        <CheckboxCell
                            as={TableHead}
                            id={SELECT_ALL_ID}
                            // The shared indicator draws a check mark for a
                            // mixed state too. Some rows show a dash.
                            className={MIXED}
                            aria-label="Select all issues on this page"
                            checked={
                                count === 0
                                    ? false
                                    : count === issues.length || 'indeterminate'
                            }
                            onCheckedChange={(on) =>
                                selection.onToggleAll(on === true)
                            }
                        />
                    )}
                    <TableHead>Issue</TableHead>
                    <TableHead className={cn(CHART, 'w-32')}>
                        24 hours
                    </TableHead>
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
                        selection={selection}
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
    selection,
}: {
    projectId: number;
    issue: IssueRow;
    showStatus: boolean;
    selection?: TableSelection;
}) {
    const regression = issue.status === 'unresolved' && issue.is_regression;
    const selected = selection?.selected.has(issue.id) ?? false;
    const origin = issueOrigin(issue);
    const short = shortOrigin(issue, PHONE_COLUMNS);

    return (
        <TableRow
            data-state={selected ? 'selected' : undefined}
            className="has-[a:focus-visible]:bg-muted/60"
        >
            {selection && (
                <CheckboxCell
                    as={TableCell}
                    id={selectIssueId(issue.id)}
                    aria-label={`Select ${issue.title}`}
                    checked={selected}
                    onCheckedChange={(on) =>
                        selection.onToggle(issue.id, on === true)
                    }
                />
            )}
            <TableCell className="py-3 whitespace-normal">
                <Link
                    href={issueShow({ project: projectId, issue: issue.id })}
                    title={issue.title}
                    {...{ [ISSUE_LINK_ATTRIBUTE]: issue.id }}
                    className="line-clamp-2 rounded-sm font-medium break-words text-foreground underline-offset-2 focus-ring hover:underline"
                >
                    {withBreakPoints(issueMessage(issue.title))}
                </Link>
                {origin && (
                    <p
                        title={issueOriginTitle(issue)}
                        className="mt-1 line-clamp-2 font-mono text-xs break-words text-muted-foreground"
                    >
                        {short === null || short === origin ? (
                            withBreakPoints(origin)
                        ) : (
                            <>
                                <span className="max-sm:hidden">
                                    {withBreakPoints(origin)}
                                </span>
                                <span className="sm:hidden">
                                    {withBreakPoints(short)}
                                </span>
                            </>
                        )}
                    </p>
                )}
                <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                    <span className="shrink-0 font-mono text-xs text-muted-foreground">
                        {issue.short_id}
                    </span>
                    <LevelBadge level={issue.level} />
                    {(showStatus || regression) && (
                        <StatusBadge
                            status={issue.status}
                            regression={issue.is_regression}
                        />
                    )}
                </div>
                <p className="mt-1.5 flex flex-wrap gap-x-3 font-mono text-xs text-muted-foreground tabular-nums xl:hidden">
                    <span>{plural(issue.times_seen, 'event')}</span>
                    <span>
                        {issue.times_sampled > 0 && 'at least '}
                        {plural(issue.users_seen, 'user')}
                    </span>
                    {issue.assignee && (
                        <span className="min-w-0 truncate font-sans">
                            {issue.assignee.name}
                        </span>
                    )}
                </p>
            </TableCell>
            <TableCell className={CHART}>
                <Sparkline values={issue.sparkline} width={104} height={24} />
            </TableCell>
            <TableCell
                className={cn(WIDE, 'text-right font-mono text-foreground')}
            >
                {formatCount(issue.times_seen)}
            </TableCell>
            <TableCell className={cn(WIDE, 'text-right font-mono')}>
                {issue.times_sampled > 0 && (
                    <span className="block text-xs text-muted-foreground">
                        at least
                    </span>
                )}{' '}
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
