import { Link } from '@inertiajs/react';
import { Fragment, type ReactNode } from 'react';

import { LevelBadge } from '@/components/issues/LevelBadge';
import { ISSUE_LINK_ATTRIBUTE } from '@/components/issues/list/rowFocus';
import { isRegression, Regression } from '@/components/issues/Regression';
import { StatusBadge } from '@/components/issues/StatusBadge';
import {
    breakParts,
    issueMessage,
    issueOriginTitle,
    ORIGIN_SEPARATOR,
    originParts,
    shortOrigin,
} from '@/lib/issue-title';
import { rowLink } from '@/lib/row-link';
import { show as issueShow } from '@/routes/projects/issues';
import type { IssueRow } from '@/types/issues';

/** A click on the row opens the issue of its title link. */
export const ISSUE_ROW_LINK = rowLink(`[${ISSUE_LINK_ATTRIBUTE}]`);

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
const PHONE_COLUMNS = 34;

/**
 * The class and the place of the error. On a phone they have at most two
 * rows. On a wide screen they have one, and the class is cut first, because
 * the place says more.
 */
function Origin({ issue }: { issue: Pick<IssueRow, 'title' | 'culprit'> }) {
    const [first, second] = originParts(issue);

    if (first === undefined) {
        return null;
    }

    return (
        <p
            data-slot="issue-origin"
            title={issueOriginTitle(issue)}
            className="min-w-0 basis-full font-mono text-muted-foreground sm:grow sm:basis-56"
        >
            <span className="line-clamp-2 break-words sm:hidden">
                {withBreakPoints(shortOrigin(issue, PHONE_COLUMNS) ?? '')}
            </span>
            <span className="flex max-sm:hidden">
                {second === undefined ? (
                    <span className="truncate">{first}</span>
                ) : (
                    <>
                        <span className="min-w-8 shrink-999 truncate">
                            {first}
                        </span>
                        <span className="shrink-0 whitespace-pre">
                            {ORIGIN_SEPARATOR}
                        </span>
                        <span className="truncate">{second}</span>
                    </>
                )}
            </span>
        </p>
    );
}

/** The fields of an issue that its summary shows. */
export type SummaryIssue = Pick<
    IssueRow,
    | 'id'
    | 'short_id'
    | 'title'
    | 'culprit'
    | 'level'
    | 'status'
    | 'is_regression'
    | 'regressed_at'
    | 'regressed_in_release'
>;

type IssueSummaryProps = {
    projectId: number;
    issue: SummaryIssue;
    /** For a list with issues of more than one status. */
    showStatus: boolean;
    /** The values of the columns that a small screen hides. */
    children?: ReactNode;
};

/**
 * The issue cell of each table of issues. Line 1 is the message and links to
 * the issue. Line 2 is the state, the class and the place of the error. Give
 * `ISSUE_ROW_LINK` to the row, so that a click on the row opens the issue.
 */
export function IssueSummary({
    projectId,
    issue,
    showStatus,
    children,
}: IssueSummaryProps) {
    const regression = isRegression(issue);

    return (
        <div className="flex min-w-0 flex-col gap-1 text-xs">
            <Link
                href={issueShow({ project: projectId, issue: issue.id })}
                title={issue.title}
                {...{ [ISSUE_LINK_ATTRIBUTE]: issue.id }}
                className="line-clamp-2 self-start rounded-sm text-base font-medium break-words text-foreground underline-offset-2 focus-ring hover:underline sm:text-sm"
            >
                {withBreakPoints(issueMessage(issue.title))}
            </Link>
            <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                <span className="shrink-0 font-mono text-muted-foreground">
                    {issue.short_id}
                </span>
                {/* A regression says more than the level, so it is first. */}
                {regression && <Regression issue={issue} compact />}
                <LevelBadge level={issue.level} />
                {showStatus && !regression && (
                    <StatusBadge status={issue.status} />
                )}
                <Origin issue={issue} />
            </div>
            {children}
        </div>
    );
}
