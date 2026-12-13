import { Link } from '@inertiajs/react';
import { useId } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { formatCount } from '@/lib/format';
import type { IssueFilters, TagFilter } from '@/lib/issue-filters';
import {
    addTagFilter,
    DEFAULT_ISSUE_FILTERS,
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
 * Returns the link of the issue list with the tag added, or null when the
 * 3-tag limit blocks the tag. A tag that is already a filter keeps its link.
 */
function tagHref(
    path: string,
    filters: IssueFilters,
    tag: TagFilter,
): string | null {
    const next = addTagFilter(filters, tag);
    const isFilter = filters.tags.some(
        (other) => other.key === tag.key && other.value === tag.value,
    );

    return next === filters && !isFilter ? null : issueFiltersHref(path, next);
}

type TagValueRowProps = {
    value: TagSummaryData['values'][number];
    /** Null when the tag limit blocks the value. */
    href: string | null;
    limitId: string;
};

function TagValueRow({ value, href, limitId }: TagValueRowProps) {
    const text = 'min-w-0 flex-1 truncate font-mono';

    return (
        <li className="flex items-center gap-1">
            <div className="relative min-w-0 flex-1 overflow-hidden rounded-sm">
                <div
                    aria-hidden="true"
                    className="absolute inset-y-0 left-0 bg-foreground/8"
                    style={{ width: `${Math.max(2, value.share * 100)}%` }}
                />
                <div className="relative flex items-center gap-2 px-1.5 py-1 text-xs pointer-coarse:py-2.5">
                    {href === null ? (
                        <span
                            aria-disabled="true"
                            aria-describedby={limitId}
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
            </div>
            <CopyButton
                value={value.value}
                label={`Copy the value ${value.value}`}
            />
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
                                {tag.values.map((item) => (
                                    <TagValueRow
                                        key={item.value}
                                        value={item}
                                        href={tagHref(issuesPath, filters, {
                                            key: tag.key,
                                            value: item.value,
                                        })}
                                        limitId={limitId}
                                    />
                                ))}
                            </ul>
                        </div>
                    ))}
                </div>
            )}
        </section>
    );
}
