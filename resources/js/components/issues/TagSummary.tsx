import { Link } from '@inertiajs/react';
import { useId } from 'react';

import { formatCount } from '@/lib/format';
import type { IssueFilters, TagFilter } from '@/lib/issue-filters';
import {
    addTagFilter,
    DEFAULT_ISSUE_FILTERS,
    hasTagFilter,
    issueFiltersHref,
    MAX_TAG_FILTERS,
} from '@/lib/issue-filters';
import type { TagSummary as TagSummaryData } from '@/types/issues';

type TagSummaryProps = {
    tags: TagSummaryData[];
    /** The path of the issue list of the project. */
    issuesPath: string;
    /** The filters that a value link adds its tag to. */
    filters?: IssueFilters;
};

function percent(share: number): string {
    const value = share * 100;

    return value < 1 ? '<1%' : `${Math.round(value)}%`;
}

/**
 * The URL splits a tag filter at the first colon, so a key with a colon
 * cannot be a filter. A value with a colon can.
 */
function canFilterByKey(key: string): boolean {
    return !key.includes(':');
}

/**
 * Returns the link of the issue list with the tag added, or null when the
 * 3-tag limit blocks the tag. A tag that is already a filter keeps its link.
 */
function tagHref(
    path: string,
    filters: IssueFilters,
    atLimit: boolean,
    tag: TagFilter,
): string | null {
    if (hasTagFilter(filters, tag)) {
        return issueFiltersHref(path, filters);
    }

    return atLimit ? null : issueFiltersHref(path, addTagFilter(filters, tag));
}

type TagValueRowProps = {
    value: TagSummaryData['values'][number];
    /** Null when the value has no link. */
    href: string | null;
    /** The id of the text that tells why the value has no link. */
    describedBy?: string;
};

function TagValueRow({ value, href, describedBy }: TagValueRowProps) {
    // text-xs is 16 px high. With py-3 a touch target is 40 px high.
    const text = 'min-w-0 flex-1 truncate py-1 font-mono pointer-coarse:py-3';

    return (
        <li className="relative min-w-0 overflow-hidden rounded-sm">
            <div
                aria-hidden="true"
                className="absolute inset-y-0 left-0 bg-foreground/8"
                style={{ width: `${Math.max(2, value.share * 100)}%` }}
            />
            <div className="relative flex items-center gap-2 px-1.5 text-xs">
                {href === null ? (
                    <span
                        aria-describedby={describedBy}
                        title={value.value}
                        className={`${text} text-muted-foreground`}
                    >
                        {value.value}
                    </span>
                ) : (
                    <Link
                        href={href}
                        title={value.value}
                        className={`${text} rounded-sm text-foreground underline-offset-2 focus-ring hover:underline`}
                    >
                        {value.value}
                    </Link>
                )}
                <span className="shrink-0 font-mono text-muted-foreground tabular-nums">
                    {formatCount(value.count)} {percent(value.share)}
                </span>
            </div>
        </li>
    );
}

/** The top values of each tag. A value link filters the issue list by it. */
export function TagSummary({
    tags,
    issuesPath,
    filters = DEFAULT_ISSUE_FILTERS,
}: TagSummaryProps) {
    const id = useId();
    const limitId = `${id}-limit`;
    const atLimit = filters.tags.length >= MAX_TAG_FILTERS;

    return (
        <section
            aria-labelledby={`${id}-title`}
            className="min-w-0 rounded-xl bg-card shadow-sm ring-1 ring-edge"
        >
            <header className="px-4 pt-4 pb-3">
                <h2
                    id={`${id}-title`}
                    className="text-base font-semibold text-foreground"
                >
                    Tags
                </h2>
                <p className="text-sm text-muted-foreground">
                    The top values in the last 5,000 events. Select a value to
                    show the issues with that tag.
                </p>
                {atLimit && (
                    <p id={limitId} className="mt-2 text-sm text-body">
                        You can filter by {MAX_TAG_FILTERS} tags at most. Remove
                        a tag filter to add another.
                    </p>
                )}
            </header>

            {tags.length === 0 ? (
                <p className="px-4 pb-4 text-sm text-muted-foreground">
                    No tags.
                </p>
            ) : (
                <div className="divide-y divide-border border-t border-border">
                    {tags.map((tag, index) => (
                        <div key={tag.key} className="px-4 py-3">
                            <div className="mb-1.5 flex items-baseline justify-between gap-2">
                                <h3
                                    id={`${id}-key-${index}`}
                                    title={tag.key}
                                    className="min-w-0 truncate font-mono text-xs font-medium text-foreground"
                                >
                                    {tag.key}
                                </h3>
                                <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
                                    {formatCount(tag.total)}
                                </span>
                            </div>
                            <ul
                                aria-labelledby={`${id}-key-${index}`}
                                className="flex flex-col gap-1"
                            >
                                {tag.values.map((item) =>
                                    canFilterByKey(tag.key) ? (
                                        <TagValueRow
                                            key={item.value}
                                            value={item}
                                            href={tagHref(
                                                issuesPath,
                                                filters,
                                                atLimit,
                                                {
                                                    key: tag.key,
                                                    value: item.value,
                                                },
                                            )}
                                            describedBy={limitId}
                                        />
                                    ) : (
                                        <TagValueRow
                                            key={item.value}
                                            value={item}
                                            href={null}
                                        />
                                    ),
                                )}
                            </ul>
                        </div>
                    ))}
                </div>
            )}
        </section>
    );
}
