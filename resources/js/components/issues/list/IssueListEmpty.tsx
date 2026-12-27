import { Link } from '@inertiajs/react';

import { EmptyState } from '@/components/common/EmptyState';
import { Button } from '@/components/ui/button';
import type { IssueFilters } from '@/lib/issue-filters';
import {
    hasActiveFilters,
    ISSUE_STATUS_LABELS,
    issueFiltersHref,
    withPage,
} from '@/lib/issue-filters';
import { firstEvent } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { IssueListNotes } from '@/types/common';
import type { StatusCounts } from '@/types/issues';

/**
 * A search word such as `is:unresolved` or `level:error`. The search reads
 * only the title and the culprit, so such a word matches no issue.
 */
const FILTER_WORD = /(^|\s)(?!https?:)[a-z_]+:\S/i;

/** The hint for a search that looks like a filter. */
export function searchHint(query: string | null): string | null {
    if (query === null || !FILTER_WORD.test(query)) {
        return null;
    }

    return 'The search reads only the title and the culprit. It does not know words such as is:unresolved. Use the status tabs and the filters.';
}

function emptyTitle(filters: IssueFilters): string {
    return filters.status === 'all'
        ? 'No issues.'
        : `No ${ISSUE_STATUS_LABELS[filters.status].toLowerCase()} issues.`;
}

/** Why no issue matches, for the filters that have one common cause. */
function reason(filters: IssueFilters, notes: IssueListNotes): string | null {
    if (filters.user !== null) {
        return notes.hides_emails
            ? 'This project hides email addresses. Search by user id or username.'
            : `No error has the user ${filters.user}. Make sure that your app sends the user.`;
    }

    if (filters.url !== null) {
        return `No error has a URL that starts with ${filters.url}. The search does not read the domain or the query.`;
    }

    const [tag] = filters.tags;

    return tag === undefined
        ? null
        : `No error has the tag ${tag.key}:${tag.value}. The value must be exact.`;
}

type IssueListEmptyProps = {
    notes?: IssueListNotes;
    /** Shows the matches of each status. */
    onShowAll?: () => void;
    projectId: number;
    filters: IssueFilters;
    /** Undefined when the counts did not load. */
    counts: StatusCounts | undefined;
    /** The project had an issue one time, also when a person deleted it. */
    hadIssue?: boolean;
    onClearFilters: () => void;
};

/**
 * The empty list: no match, a page past the end, or no issue yet.
 * "This page has no issues." is for a page number past the end, for
 * example after the last issues of the last page are resolved.
 */
export function IssueListEmpty({
    projectId,
    filters,
    counts,
    hadIssue = false,
    notes = {},
    onShowAll,
    onClearFilters,
}: IssueListEmptyProps) {
    if (hasActiveFilters(filters)) {
        const elsewhere = notes.elsewhere ?? 0;

        if (elsewhere > 0) {
            return (
                <EmptyState
                    variant="no-results"
                    title={emptyTitle(filters)}
                    description={`${elsewhere === 1 ? '1 issue matches' : `${elsewhere} issues match`} in other statuses.`}
                    clearLabel="Show all statuses"
                    onClearFilters={onShowAll ?? onClearFilters}
                />
            );
        }

        return (
            <EmptyState
                variant="no-results"
                title="No issue matches these filters."
                description={
                    reason(filters, notes) ??
                    searchHint(filters.query) ??
                    'Change the search or the filters to see more issues.'
                }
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

    if (total === 0 && hadIssue) {
        return (
            <EmptyState
                title="No issues."
                description="Each issue of this project was deleted. A new error shows here within seconds."
            />
        );
    }

    if (total === 0) {
        return (
            <EmptyState
                title="No errors yet."
                description="Send an error from your app with a Mothtrap SDK and a key of this project."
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
