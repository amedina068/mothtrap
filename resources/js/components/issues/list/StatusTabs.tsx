import type { InertiaLinkProps } from '@inertiajs/react';
import { Deferred, Link, router } from '@inertiajs/react';
import type { RefObject } from 'react';
import { useEffect, useRef, useState } from 'react';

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
    const strip = useRef<HTMLUListElement>(null);
    const more = useMoreToScroll(strip);

    return (
        <div className="flex min-w-0 flex-col gap-1">
            <nav aria-label="Issue status" className="relative min-w-0">
                {/* Large counts can make the strip wider than a phone. Then
                    the strip scrolls, not the page, and a fade at the end
                    shows that more tabs follow. The line under the tabs is
                    an inset shadow, so the scroll box clips nothing. */}
                <ul
                    ref={strip}
                    className="flex [scrollbar-width:none] overflow-x-auto shadow-[inset_0_-1px_0_var(--border)]"
                >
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
                                        'flex h-10 items-center gap-1.5 rounded-t-md border-b-2 px-2 text-sm font-medium whitespace-nowrap focus-ring-inset transition-colors outline-none sm:px-3 pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:justify-center',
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
                {more && (
                    <div
                        aria-hidden="true"
                        data-slot="scroll-cue"
                        className="pointer-events-none absolute inset-y-0 right-0 w-10 bg-linear-to-l from-background to-transparent"
                    />
                )}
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

/**
 * True while the list has more content past its right edge. It updates on
 * a scroll and when the list or a tab changes size, for example when the
 * counts load.
 */
function useMoreToScroll(ref: RefObject<HTMLElement | null>): boolean {
    const [more, setMore] = useState(false);

    useEffect(() => {
        const list = ref.current;

        // jsdom in the unit tests has no ResizeObserver.
        if (!list || typeof ResizeObserver === 'undefined') {
            return;
        }

        const update = () =>
            setMore(list.scrollLeft + list.clientWidth < list.scrollWidth - 1);
        const observer = new ResizeObserver(update);

        observer.observe(list);
        Array.from(list.children).forEach((tab) => observer.observe(tab));
        list.addEventListener('scroll', update, { passive: true });
        update();

        return () => {
            observer.disconnect();
            list.removeEventListener('scroll', update);
        };
    }, [ref]);

    return more;
}
