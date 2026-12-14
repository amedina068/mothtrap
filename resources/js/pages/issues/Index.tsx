import { Deferred, Head, router, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { ErrorState } from '@/components/common/ErrorState';
import { PageSkeleton } from '@/components/common/PageSkeleton';
import { Pagination } from '@/components/common/Pagination';
import { BulkBar } from '@/components/issues/list/BulkBar';
import { IssueFilters } from '@/components/issues/list/IssueFilters';
import { IssueListEmpty } from '@/components/issues/list/IssueListEmpty';
import { IssueTable, selectIssueId } from '@/components/issues/list/IssueTable';
import { SortSelect } from '@/components/issues/list/SortSelect';
import { StatusTabs } from '@/components/issues/list/StatusTabs';
import { useIssueSelection } from '@/components/issues/list/useIssueSelection';
import { useListFailure } from '@/hooks/use-list-failure';
import AppLayout from '@/layouts/AppLayout';
import type { IssueFilters as Filters } from '@/lib/issue-filters';
import {
    issueFiltersHref,
    parseIssueFilters,
    serializeIssueFilters,
    withIssueFilters,
    withoutFilters,
} from '@/lib/issue-filters';
import { show as projectShow } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { ListVisit, Page } from '@/types/common';
import type { FilterOptions, IssueRow, StatusCounts } from '@/types/issues';
import type { Member } from '@/types/members';
import type { ProjectRef } from '@/types/projects';

type IssuesIndexProps = {
    project: ProjectRef;
    issues: Page<IssueRow>;
    // Deferred props: undefined until the second request loads them.
    issues_total?: number;
    statusCounts?: StatusCounts;
    filters_options?: FilterOptions;
    members?: Member[];
    can: { update: boolean };
};

/** A list visit that runs: its URL and the filters that it asks for. */
type PendingVisit = { href: string; filters: Filters };

/**
 * Where the focus goes after the next list of a bulk change. After the
 * change, the next row gets it when the changed rows left the page. After
 * an Undo, the first changed row gets it.
 */
type FocusRequest = {
    ids: number[];
    order: number[];
    after: 'change' | 'undo';
};

/** The row after the changed rows, else the row before them, else the first. */
function nextRowId(request: FocusRequest, ids: number[]): number | undefined {
    const changed = new Set(request.ids);
    const start = request.order.findIndex((id) => changed.has(id));
    const kept = (id: number) => !changed.has(id) && ids.includes(id);

    return (
        request.order.slice(start).find(kept) ??
        request.order.slice(0, start).reverse().find(kept) ??
        ids[0]
    );
}

export default function Index({
    project,
    issues,
    issues_total,
    statusCounts,
    filters_options,
    members,
    can,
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
    const { failure, clear, handlersFor } = useListFailure();
    // A new page gets the focus here, because the clicked link can go away.
    const heading = useRef<HTMLHeadingElement>(null);
    // True from a list change until the total of the new list loads.
    const [totalStale, setTotalStale] = useState(false);
    const rowIds = issues.data.map((issue) => issue.id);
    const selection = useIssueSelection(
        rowIds,
        serializeIssueFilters({ ...filters, page: 1 }),
    );
    const focusRequest = useRef<FocusRequest | null>(null);
    // A change lands after its list can already show, so it counts up.
    const [changesLanded, setChangesLanded] = useState(0);

    useEffect(() => {
        const request = focusRequest.current;
        const ids = issues.data.map((issue) => issue.id);

        if (request === null) {
            return;
        }

        focusRequest.current = null;
        let target: number | undefined;

        if (request.after === 'undo') {
            target = request.ids.find((id) => ids.includes(id));
        } else if (!request.ids.some((id) => ids.includes(id))) {
            target = nextRowId(request, ids);
        } else {
            // The rows stay, and the focus stays in the bulk bar.
            return;
        }

        // When the focus leaves the toaster, Sonner focuses the element of
        // the time before the toast. Let it do that first, so it does not
        // take the focus back from the row.
        const active = document.activeElement;

        if (
            active instanceof HTMLElement &&
            active.closest('[data-sonner-toaster]')
        ) {
            active.blur();
        }

        const row = target && document.getElementById(selectIssueId(target));
        (row || heading.current)?.focus();
    }, [issues.data, changesLanded]);

    function requestFocus(ids: number[], after: FocusRequest['after']): void {
        focusRequest.current = { ids, order: rowIds, after };
    }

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
                clear();
                router.reload({
                    only: ['issues_total'],
                    onSuccess: () => setTotalStale(false),
                });
            },
            // The error state replaces the global toast.
            ...handlersFor(href),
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
                    selection={
                        can.update
                            ? {
                                  selected: selection.selected,
                                  onToggle: selection.toggle,
                                  onToggleAll: selection.toggleAll,
                              }
                            : undefined
                    }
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
                    focusTarget={heading}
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
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold text-foreground"
                    >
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

                {!can.update && (
                    <p className="text-sm text-muted-foreground">
                        You can view these issues. Ask an admin to change their
                        status.
                    </p>
                )}

                {list}

                {can.update && (
                    <BulkBar
                        projectId={project.id}
                        status={urlFilters.status}
                        issues={
                            failure
                                ? []
                                : issues.data.filter((issue) =>
                                      selection.selected.has(issue.id),
                                  )
                        }
                        members={members}
                        onClear={() => {
                            selection.toggleAll(false);
                            document
                                .getElementById('select-all-issues')
                                ?.focus();
                        }}
                        onChanged={(ids) => {
                            requestFocus(ids, 'change');
                            setChangesLanded((count) => count + 1);
                        }}
                        onUndo={(ids) => requestFocus(ids, 'undo')}
                    />
                )}
            </div>
        </AppLayout>
    );
}
