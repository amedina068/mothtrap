import { Deferred, Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { ErrorState } from '@/components/common/ErrorState';
import { PageSkeleton } from '@/components/common/PageSkeleton';
import { Pagination } from '@/components/common/Pagination';
import { IssueFilters } from '@/components/issues/list/IssueFilters';
import { IssueListEmpty } from '@/components/issues/list/IssueListEmpty';
import { IssueTable } from '@/components/issues/list/IssueTable';
import { SortSelect } from '@/components/issues/list/SortSelect';
import { StatusTabs } from '@/components/issues/list/StatusTabs';
import AppLayout from '@/layouts/AppLayout';
import { httpErrorMessage } from '@/lib/http-errors';
import type { IssueFilters as Filters } from '@/lib/issue-filters';
import {
    issueFiltersHref,
    parseIssueFilters,
    withIssueFilters,
    withoutFilters,
} from '@/lib/issue-filters';
import { show as projectShow } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { ListVisit, Page } from '@/types/common';
import type { FilterOptions, IssueRow, StatusCounts } from '@/types/issues';
import type { ProjectRef } from '@/types/projects';

type IssuesIndexProps = {
    project: ProjectRef;
    issues: Page<IssueRow>;
    // Deferred props: undefined until the second request loads them.
    issues_total?: number;
    statusCounts?: StatusCounts;
    filters_options?: FilterOptions;
};

/** A list visit that runs: its URL and the filters that it asks for. */
type PendingVisit = { href: string; filters: Filters };

/** A list visit that did not load: its URL and what to tell the user. */
type Failure = { href: string; message: string };

export default function Index({
    project,
    issues,
    issues_total,
    statusCounts,
    filters_options,
}: IssuesIndexProps) {
    // The URL owns the status, the sort, the page and the filters.
    const urlFilters = parseIssueFilters(usePage().url);
    const issuesPath = issuesIndex(project.id).url;
    // The newest list visit, until it finishes. A new visit cancels the
    // visit before it, so each change builds on the newest requested
    // filters, not on the URL of the last finished visit. Then two
    // overlapping changes, for example a search and a level, both stay.
    const [pending, setPending] = useState<PendingVisit | null>(null);
    const filters = pending?.filters ?? urlFilters;
    const loading = pending !== null;
    const [failure, setFailure] = useState<Failure | null>(null);
    // True from a list change until the total of the new list loads.
    const [totalStale, setTotalStale] = useState(false);

    /**
     * Only the rows reload. The counts stay, and the total of the new list
     * loads after the rows, off the path of the first paint.
     */
    function listVisit(href: string): ListVisit {
        return {
            only: ['issues'],
            preserveState: true,
            preserveScroll: true,
            replace: true,
            onStart: () => {
                setPending((current) =>
                    current?.href === href
                        ? current
                        : { href, filters: parseIssueFilters(href) },
                );
                setTotalStale(true);
            },
            // A cancelled visit also finishes. It must not clear the newer one.
            onFinish: () =>
                setPending((current) =>
                    current?.href === href ? null : current,
                ),
            onSuccess: () => {
                setFailure(null);
                router.reload({
                    only: ['issues_total'],
                    onSuccess: () => setTotalStale(false),
                });
            },
            // Return false: the error state replaces the global toast.
            onHttpException: (response) => {
                setFailure({
                    href,
                    message: httpErrorMessage(response.status),
                });

                return false;
            },
            onNetworkError: () => {
                setFailure({
                    href,
                    message: 'Check the network, then try again.',
                });

                return false;
            },
        };
    }

    function visit(href: string): void {
        router.get(href, {}, listVisit(href));
    }

    function show(next: Filters): void {
        const href = issueFiltersHref(issuesPath, next);

        // Set now, not in onStart: a change in the same tick builds on it.
        setPending({ href, filters: next });
        visit(href);
    }

    function clearFilters(): void {
        show(withoutFilters(filters));
    }

    // The rows and the empty state show the finished visit, so they read
    // the filters of the URL.
    let list;

    if (failure) {
        list = (
            <ErrorState
                title="The issues did not load."
                description={failure.message}
                retrying={loading}
                onRetry={() => visit(failure.href)}
            />
        );
    } else if (issues.data.length > 0) {
        list = (
            <>
                <IssueTable
                    projectId={project.id}
                    issues={issues.data}
                    filters={urlFilters}
                    busy={loading}
                />
                <Pagination
                    meta={{
                        ...issues.meta,
                        total: totalStale ? null : (issues_total ?? null),
                    }}
                    // A new page starts at the top of the list.
                    visit={(href) => ({
                        ...listVisit(href),
                        preserveScroll: false,
                    })}
                />
            </>
        );
    } else {
        list = (
            <Deferred
                data="statusCounts"
                fallback={
                    <PageSkeleton
                        variant="section"
                        label="Loading the issues"
                    />
                }
                rescue={
                    <IssueListEmpty
                        projectId={project.id}
                        filters={urlFilters}
                        counts={undefined}
                        onClearFilters={clearFilters}
                    />
                }
            >
                {statusCounts && (
                    <IssueListEmpty
                        projectId={project.id}
                        filters={urlFilters}
                        counts={statusCounts}
                        onClearFilters={clearFilters}
                    />
                )}
            </Deferred>
        );
    }

    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: projectShow(project.id) },
                { title: 'Issues', href: issuesPath },
            ]}
        >
            <Head title={`Issues - ${project.name}`} />

            <div className="flex flex-col gap-6">
                <header className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold text-foreground">
                        Issues
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        The errors of {project.name}, grouped by fingerprint.
                    </p>
                </header>

                <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                    <StatusTabs
                        filters={filters}
                        issuesPath={issuesPath}
                        counts={statusCounts}
                        visit={listVisit}
                    />
                    <SortSelect
                        value={filters.sort}
                        onChange={(sort) =>
                            show(withIssueFilters(filters, { sort }))
                        }
                    />
                </div>

                <IssueFilters
                    filters={filters}
                    options={filters_options}
                    onChange={show}
                    loading={loading}
                    showClear={failure !== null || issues.data.length > 0}
                />

                {list}
            </div>
        </AppLayout>
    );
}
