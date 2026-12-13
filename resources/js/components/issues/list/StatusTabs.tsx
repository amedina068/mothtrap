import type { InertiaLinkProps } from '@inertiajs/react';
import { Deferred, Link, router } from '@inertiajs/react';

import type { StatusCounts } from '@/components/issues/list/IssueTable';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { formatCount } from '@/lib/format';
import type { IssueFilters, IssueStatusFilter } from '@/lib/issue-filters';
import {
    ISSUE_STATUS_FILTERS,
    issueFiltersHref,
    withIssueFilters,
} from '@/lib/issue-filters';
import { cn } from '@/lib/utils';

/** The visit options of a link that changes the list in place. */
export type ListVisit = Pick<
    InertiaLinkProps,
    | 'only'
    | 'preserveState'
    | 'preserveScroll'
    | 'replace'
    | 'onStart'
    | 'onFinish'
    | 'onSuccess'
    | 'onHttpException'
    | 'onNetworkError'
>;

const LABELS: Record<IssueStatusFilter, string> = {
    unresolved: 'Unresolved',
    resolved: 'Resolved',
    muted: 'Muted',
    all: 'All',
};

type StatusTabsProps = {
    filters: IssueFilters;
    issuesPath: string;
    /** The deferred `statusCounts` prop. Undefined until it loads. */
    counts: StatusCounts | undefined;
    /** The visit options of the link to the given href. */
    visit: (href: string) => ListVisit;
};

/**
 * The status tabs of the issue list. Each tab is a link, so the URL owns
 * the status. The counts load after the rows and show a skeleton first.
 * If the counts do not load, a message under the tabs offers a retry.
 */
export function StatusTabs({
    filters,
    issuesPath,
    counts,
    visit,
}: StatusTabsProps) {
    return (
        <div className="flex min-w-0 flex-col gap-1">
            <nav aria-label="Issue status" className="min-w-0">
                <ul className="flex border-b border-border">
                    {ISSUE_STATUS_FILTERS.map((status) => {
                        const href = issueFiltersHref(
                            issuesPath,
                            withIssueFilters(filters, { status }),
                        );
                        const current = filters.status === status;

                        return (
                            <li key={status}>
                                <Link
                                    href={href}
                                    {...visit(href)}
                                    aria-current={current ? 'page' : undefined}
                                    className={cn(
                                        '-mb-px flex h-10 items-center gap-1.5 rounded-t-md border-b-2 px-2 text-sm font-medium whitespace-nowrap focus-ring transition-colors outline-none sm:px-3 pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:justify-center',
                                        current
                                            ? 'border-primary text-foreground'
                                            : 'border-transparent text-muted-foreground hover:text-foreground',
                                    )}
                                >
                                    {LABELS[status]}
                                    {status !== 'all' && (
                                        <Deferred
                                            data="statusCounts"
                                            // The message under the tabs says
                                            // that the counts did not load.
                                            rescue={() => null}
                                            fallback={
                                                <Skeleton
                                                    aria-hidden="true"
                                                    className="h-4 w-5"
                                                />
                                            }
                                        >
                                            {counts && (
                                                <span className="font-mono text-xs text-muted-foreground tabular-nums">
                                                    {formatCount(
                                                        counts[status],
                                                    )}
                                                    <span className="sr-only">
                                                        {' issues'}
                                                    </span>
                                                </span>
                                            )}
                                        </Deferred>
                                    )}
                                </Link>
                            </li>
                        );
                    })}
                </ul>
            </nav>
            <Deferred
                data="statusCounts"
                fallback={() => null}
                rescue={({ reloading }) => (
                    <p
                        role="status"
                        className="flex flex-wrap items-center gap-x-1 text-sm text-muted-foreground"
                    >
                        The counts did not load.
                        <Button
                            variant="link"
                            size="sm"
                            className="px-1"
                            loading={reloading}
                            onClick={() =>
                                router.reload({ only: ['statusCounts'] })
                            }
                        >
                            Try again
                        </Button>
                    </p>
                )}
            >
                {null}
            </Deferred>
        </div>
    );
}
