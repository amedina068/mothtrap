import { Deferred, Head, router, usePage } from '@inertiajs/react';
import { Keyboard } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { NobodyBanner } from '@/components/alerts/NobodyBanner';
import { ErrorState } from '@/components/common/ErrorState';
import { PageSkeleton } from '@/components/common/PageSkeleton';
import { Pagination } from '@/components/common/Pagination';
import { BulkBar } from '@/components/issues/list/BulkBar';
import { DiscardedNotice } from '@/components/issues/list/DiscardedNotice';
import { FreshPill } from '@/components/issues/list/FreshPill';
import { IssueFilters } from '@/components/issues/list/IssueFilters';
import { IssueListEmpty } from '@/components/issues/list/IssueListEmpty';
import { IssueTable, SELECT_ALL_ID } from '@/components/issues/list/IssueTable';
import { LossNotice } from '@/components/issues/list/LossNotice';
import {
    focusedIssueId,
    moveRowFocus,
} from '@/components/issues/list/rowFocus';
import type { ShortcutHelp } from '@/components/issues/list/ShortcutsDialog';
import { ShortcutsDialog } from '@/components/issues/list/ShortcutsDialog';
import { SortSelect } from '@/components/issues/list/SortSelect';
import { StatusTabs } from '@/components/issues/list/StatusTabs';
import { useBulkFocus } from '@/components/issues/list/useBulkFocus';
import { useIssueSelection } from '@/components/issues/list/useIssueSelection';
import { Button } from '@/components/ui/button';
import type { Hotkey } from '@/hooks/use-hotkeys';
import { useHotkeys } from '@/hooks/use-hotkeys';
import { useLivePoll } from '@/hooks/use-live-poll';
import { useMutation } from '@/hooks/use-mutation';
import { useListFailure } from '@/hooks/use-request-failure';
import AppLayout from '@/layouts/AppLayout';
import type { IssueFilters as Filters } from '@/lib/issue-filters';
import {
    issueFiltersHref,
    parseIssueFilters,
    serializeIssueFilters,
    withIssueFilters,
    withoutFilters,
} from '@/lib/issue-filters';
import { rememberIssueList } from '@/lib/issue-history';
import { show as projectShow } from '@/routes/projects';
import { index as alertsIndex } from '@/routes/projects/alerts';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { SilentAlerts } from '@/types/channels';
import type { IssueListNotes, ListVisit, Page } from '@/types/common';
import type {
    DiscardedTotals,
    FilterOptions,
    IssueRow,
    StatusCounts,
} from '@/types/issues';
import type { Member } from '@/types/members';
import type { EventLoss, ProjectRef } from '@/types/projects';

type IssuesIndexProps = {
    project: ProjectRef;
    issues: Page<IssueRow> & { meta: IssueListNotes };
    // Deferred props: undefined until the second request loads them.
    issues_total?: number;
    statusCounts?: StatusCounts;
    filters_options?: FilterOptions;
    members?: Member[];
    /** The events that the server lost in the last 24 hours. */
    losses: EventLoss[];
    discarded: DiscardedTotals | null;
    silent_alerts: SilentAlerts | null;
    can: { update: boolean; manage: boolean };
    /** The server time of the rows. The poll sends it back as `since`. */
    as_of: string;
    /** Optional: the poll loads it. The issues with an event after `as_of`. */
    fresh?: number;
    /** The filters as the server read them, for the path of `url`. */
    filters: { url: string; url_path: string };
};

// Module constants, so the poll gets the same arrays on each render.
const FRESH_PROPS = ['fresh', 'losses'];
const SHOW_FRESH_PROPS = ['issues', 'as_of', 'fresh', 'statusCounts', 'losses'];

const SHORTCUT_HELP: Record<string, ShortcutHelp> = {
    j: {
        key: 'j',
        label: 'Go to the next issue',
        button: 'Tab to the next issue title',
    },
    k: {
        key: 'k',
        label: 'Go to the previous issue',
        button: 'Shift and Tab to the previous issue title',
    },
    e: {
        key: 'e',
        label: 'Resolve the selected issues, or the issue with the focus',
        button: 'Resolve in the bar of the selected issues',
    },
    '/': {
        key: '/',
        label: 'Search the issues',
        button: 'Tab to the search field',
    },
    '?': {
        key: '?',
        label: 'Show the keyboard shortcuts',
        button: 'Show the keyboard shortcuts',
    },
};

/** A list visit that runs: its URL and the filters that it asks for. */
type PendingVisit = { href: string; filters: Filters };

export default function Index({
    project,
    issues,
    issues_total,
    statusCounts,
    filters_options,
    members,
    losses,
    discarded,
    silent_alerts,
    can,
    as_of,
    fresh,
    filters: read,
}: IssuesIndexProps) {
    // The URL owns the status, the sort, the page and the filters.
    const { url, props } = usePage();
    const { workspace } = props;
    const urlFilters = parseIssueFilters(url);
    const issuesPath = issuesIndex(project.id).url;
    const listQuery = serializeIssueFilters(urlFilters);

    // The delete on the issue page comes back to this list.
    useEffect(() => {
        rememberIssueList(project.id, listQuery);
    }, [project.id, listQuery]);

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
    const bulkFocus = useBulkFocus(issues.data, heading);
    const { changeIssueState } = useMutation();
    const [helpOpen, setHelpOpen] = useState(false);
    const [showingFresh, setShowingFresh] = useState(false);
    const search = useRef<HTMLInputElement>(null);
    // The poll reads the newest `as_of` before each request.
    const asOf = useRef(as_of);

    useEffect(() => {
        asOf.current = as_of;
    }, [as_of]);

    const pollData = useCallback(() => ({ since: asOf.current }), []);
    const live = useLivePoll({
        only: FRESH_PROPS,
        data: pollData,
        enabled: failure === null,
    });

    /**
     * The list reloads only here, never by itself. The reload has no
     * `since`, so `fresh` comes back as 0 with a new `as_of`.
     */
    function showFresh(): void {
        router.reload({
            only: SHOW_FRESH_PROPS,
            onStart: () => setShowingFresh(true),
            onFinish: () => setShowingFresh(false),
            onSuccess: () => router.reload({ only: ['issues_total'] }),
        });
    }

    const resolveTargets = useCallback(() => {
        const focused = focusedIssueId();
        const targets = issues.data.filter((issue) =>
            selection.selected.size > 0
                ? selection.selected.has(issue.id)
                : issue.id === focused,
        );
        const open = targets.filter((issue) => issue.status !== 'resolved');

        if (open.length === 0) {
            return;
        }

        const ids = open.map((issue) => issue.id);
        changeIssueState(
            'resolve',
            project.id,
            open,
            { status: 'resolved' },
            {
                onSuccess: () => bulkFocus.onChanged(ids),
                onUndo: () => bulkFocus.onUndo(ids),
            },
        );
    }, [
        issues.data,
        selection.selected,
        changeIssueState,
        project.id,
        bulkFocus,
    ]);

    const hotkeys = useMemo<Hotkey[]>(
        () => [
            { ...SHORTCUT_HELP.j, run: () => moveRowFocus(1) },
            { ...SHORTCUT_HELP.k, run: () => moveRowFocus(-1) },
            ...(can.update
                ? [{ ...SHORTCUT_HELP.e, run: resolveTargets }]
                : []),
            { ...SHORTCUT_HELP['/'], run: () => search.current?.focus() },
            { ...SHORTCUT_HELP['?'], run: () => setHelpOpen(true) },
        ],
        [can.update, resolveTargets],
    );

    useHotkeys(hotkeys);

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

    /**
     * A full visit, not a reload of the rows: the server opens the issue of
     * the short id when the project has it. Else the list shows the search.
     */
    function openShortId(next: Filters): void {
        router.visit(issueFiltersHref(issuesPath, next));
    }

    function clearFilters(): void {
        show(withoutFilters(filters));
    }

    function showAllStatuses(): void {
        show(withIssueFilters(filters, { status: 'all' }));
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
                        notes={issues.meta}
                        onShowAll={showAllStatuses}
                        onClearFilters={clearFilters}
                        onChange={show}
                        members={members}
                    />
                }
            >
                {statusCounts && (
                    <IssueListEmpty
                        projectId={project.id}
                        filters={urlFilters}
                        counts={statusCounts}
                        hadIssue={workspace?.project?.had_issue}
                        notes={issues.meta}
                        onShowAll={showAllStatuses}
                        onClearFilters={clearFilters}
                        onChange={show}
                        members={members}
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
                    <p className="wrap-anywhere text-muted-foreground sm:text-sm">
                        Find the errors of {project.name} by title, user, URL or
                        tag.
                    </p>
                </header>

                {silent_alerts && (
                    <NobodyBanner
                        project={project}
                        silent={silent_alerts}
                        canManage={can.manage}
                        href={alertsIndex(project.id)}
                    />
                )}

                <LossNotice
                    projectId={project.id}
                    losses={losses}
                    canManage={can.manage}
                />

                <DiscardedNotice projectId={project.id} discarded={discarded} />

                <FreshPill
                    count={fresh ?? 0}
                    live={live}
                    loading={showingFresh}
                    onShow={showFresh}
                />

                <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-start sm:justify-between">
                    <StatusTabs
                        filters={filters}
                        issuesPath={issuesPath}
                        counts={statusCounts}
                        visit={listVisit}
                    />
                    <div className="flex items-center gap-2">
                        <SortSelect
                            value={filters.sort}
                            onChange={(sort) =>
                                show(withIssueFilters(filters, { sort }))
                            }
                        />
                        <Button
                            variant="ghost"
                            size="icon-sm"
                            className="pointer-coarse:hidden"
                            aria-label="Show the keyboard shortcuts"
                            title="Show the keyboard shortcuts (?)"
                            onClick={() => setHelpOpen(true)}
                        >
                            <Keyboard />
                        </Button>
                    </div>
                </div>

                <IssueFilters
                    filters={filters}
                    options={filters_options}
                    onChange={show}
                    onOpen={openShortId}
                    members={members}
                    indexing={issues.meta.indexing}
                    // The props are of the last visit, so another URL has no path yet.
                    urlPath={
                        read.url === filters.url ? read.url_path : undefined
                    }
                    searchRef={search}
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
                        canDelete={can.manage}
                        onClear={() => {
                            selection.toggleAll(false);
                            document.getElementById(SELECT_ALL_ID)?.focus();
                        }}
                        onChanged={bulkFocus.onChanged}
                        onUndo={bulkFocus.onUndo}
                    />
                )}

                <ShortcutsDialog
                    open={helpOpen}
                    onOpenChange={setHelpOpen}
                    shortcuts={Object.values(SHORTCUT_HELP).filter(
                        (help) => can.update || help.key !== 'e',
                    )}
                />
            </div>
        </AppLayout>
    );
}
