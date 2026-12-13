import type { InertiaLinkProps } from '@inertiajs/react';
import { Link, usePage } from '@inertiajs/react';
import { ChevronLeft, ChevronRight } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { formatNumber } from '@/lib/format';
import type { PageMeta } from '@/types/common';

type PaginationProps = {
    meta: PageMeta;
    /** The query parameter that carries the cursor: "page" on the web. */
    param?: string;
    /**
     * The visit options of the link to the given href, for example
     * `only: ['issues']`, so a page change reloads only the rows. Without
     * it, a link makes a full visit.
     */
    visit?: (href: string) => Omit<InertiaLinkProps, 'href'>;
};

/**
 * The previous and next links of a `Page` list. Each link keeps the filters
 * of the current URL and changes only the cursor. The component shows
 * nothing when the list has one page.
 */
export function Pagination({ meta, param = 'page', visit }: PaginationProps) {
    const { url } = usePage();
    const { from, to, total, prev_cursor: prev, next_cursor: next } = meta;

    if (prev === null && next === null) {
        return null;
    }

    function href(cursor: string): string {
        const target = new URL(url, 'http://localhost');
        target.searchParams.set(param, cursor);

        return target.pathname + target.search;
    }

    return (
        <nav
            aria-label="Pagination"
            className="flex items-center justify-between gap-3"
        >
            <p className="text-sm text-muted-foreground tabular-nums">
                {total !== null && from !== null && to !== null && (
                    <>
                        <span aria-hidden>
                            {`${formatNumber(from)}-${formatNumber(to)} of ${formatNumber(total)}`}
                        </span>
                        <span className="sr-only">
                            {`Showing ${formatNumber(from)} to ${formatNumber(to)} of ${formatNumber(total)}`}
                        </span>
                    </>
                )}
            </p>
            <div className="flex gap-2">
                {prev !== null && (
                    <Button variant="outline" size="sm" asChild>
                        <Link
                            href={href(prev)}
                            {...visit?.(href(prev))}
                            rel="prev"
                            aria-label="Previous page"
                        >
                            <ChevronLeft aria-hidden />
                            Previous
                        </Link>
                    </Button>
                )}
                {next !== null && (
                    <Button variant="outline" size="sm" asChild>
                        <Link
                            href={href(next)}
                            {...visit?.(href(next))}
                            rel="next"
                            aria-label="Next page"
                        >
                            Next
                            <ChevronRight aria-hidden />
                        </Link>
                    </Button>
                )}
            </div>
        </nav>
    );
}
