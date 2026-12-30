import { Link } from '@inertiajs/react';

import { EmptyState } from '@/components/common/EmptyState';
import { chipsOf } from '@/components/issues/list/FilterChips';
import { Button } from '@/components/ui/button';
import { formatNumber } from '@/lib/format';
import type { IssueFilters } from '@/lib/issue-filters';
import {
    applySearch,
    hasActiveFilters,
    hasSearchFilter,
    ISSUE_STATUS_LABELS,
    issueFiltersHref,
    parseSearch,
    withIssueFilters,
    withPage,
} from '@/lib/issue-filters';
import { firstEvent } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { IssueListNotes } from '@/types/common';
import type { StatusCounts } from '@/types/issues';
import type { Member } from '@/types/members';

/**
 * The filters of a search text such as `is:resolved`. The search field makes
 * filters of these words, but a link with `?query=is:resolved` or a text in
 * quotes searches the titles for them. Null when the text has no filter, or
 * has one that the list does not accept. The field itself offers the filter
 * of an email address or a URL.
 */
function filtersInSearch(filters: IssueFilters): IssueFilters | null {
    const parts = parseSearch(filters.query ?? '');

    if (parts.guess !== null || !hasSearchFilter(parts)) {
        return null;
    }

    const { next, rejected } = applySearch(filters, parts);

    return rejected.length > 0 ? null : next;
}

function emptyTitle(filters: IssueFilters): string {
    return filters.status === 'all'
        ? 'No issues.'
        : `No ${ISSUE_STATUS_LABELS[filters.status].toLowerCase()} issues.`;
}

/**
 * Why no issue matches, for one filter. With more filters, the page cannot
 * tell which one has no match. While a job adds old errors to the search,
 * it cannot tell either.
 */
function reason(filters: IssueFilters, notes: IssueListNotes): string | null {
    if (activeCount(filters) !== 1 || notes.indexing !== undefined) {
        return null;
    }

    if (filters.user !== null) {
        return `No error has the user ${filters.user}. Make sure that your app sends the user.`;
    }

    if (filters.url !== null) {
        return `No error has a URL that starts with ${filters.url}. The search does not read the domain or the query.`;
    }

    const [tag] = filters.tags;

    return tag === undefined
        ? null
        : `No error has the tag ${tag.key}:${tag.value}. The value must be exact.`;
}

/** The filters and the search. */
function activeCount(filters: IssueFilters): number {
    return chipsOf(filters).length + (filters.query === null ? 0 : 1);
}

/** One button for each filter and for the search, to remove it. */
function RemoveButtons({
    filters,
    members,
    onChange,
}: {
    filters: IssueFilters;
    members?: Member[];
    onChange: (next: IssueFilters) => void;
}) {
    const removals = [
        ...(filters.query === null
            ? []
            : [
                  {
                      key: 'query',
                      name: 'search',
                      value: filters.query,
                      without: withIssueFilters(filters, { query: null }),
                  },
              ]),
        ...chipsOf(filters, members),
    ];

    return (
        <div className="flex max-w-full flex-wrap justify-center gap-2">
            {removals.map(({ key, name, value, without }) => (
                <Button
                    key={key}
                    variant="outline"
                    size="sm"
                    className="h-auto min-h-8 max-w-full wrap-anywhere whitespace-normal pointer-coarse:min-h-10"
                    onClick={() => onChange(without)}
                >
                    Remove {name}: {value}
                </Button>
            ))}
        </div>
    );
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
    /** Takes the filters with one of them removed. */
    onChange?: (next: IssueFilters) => void;
    /** The names of the assignee choices. */
    members?: Member[];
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
    onChange,
    members,
}: IssueListEmptyProps) {
    if (hasActiveFilters(filters)) {
        const elsewhere = notes.elsewhere ?? 0;

        if (elsewhere > 0) {
            return (
                <EmptyState
                    variant="no-results"
                    title={emptyTitle(filters)}
                    description={`${elsewhere === 1 ? '1 issue matches' : `${formatNumber(elsewhere)} issues match`} in other statuses.`}
                    clearLabel="Show all statuses"
                    onClearFilters={onShowAll ?? onClearFilters}
                />
            );
        }

        const isSeveral = activeCount(filters) > 1;
        const asFilters = onChange ? filtersInSearch(filters) : null;
        const setup = filters.user === null ? undefined : notes.user_setup;

        return (
            <EmptyState
                variant="no-results"
                title={
                    isSeveral
                        ? 'No issue matches all these filters.'
                        : 'No issue matches these filters.'
                }
                description={
                    (setup && 'No error of this project has a user.') ||
                    (reason(filters, notes) ??
                        (asFilters &&
                            `The search looked for the text "${filters.query}" in the title and the culprit.`) ??
                        (isSeveral
                            ? 'Remove a filter to see more issues.'
                            : 'Change the search or the filters to see more issues.'))
                }
                action={
                    <>
                        {setup && (
                            <Button variant="link" asChild>
                                <a
                                    href={setup}
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    How to send the user
                                </a>
                            </Button>
                        )}
                        {asFilters && onChange && (
                            <Button
                                variant="outline"
                                className="h-auto min-h-9 max-w-full wrap-anywhere whitespace-normal pointer-coarse:min-h-10"
                                onClick={() => onChange(asFilters)}
                            >
                                Filter by {filters.query}
                            </Button>
                        )}
                        {isSeveral && onChange && (
                            <RemoveButtons
                                filters={filters}
                                members={members}
                                onChange={onChange}
                            />
                        )}
                    </>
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
