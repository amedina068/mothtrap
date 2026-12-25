import { Link } from '@inertiajs/react';
import { useId, useState } from 'react';

import { Button } from '@/components/ui/button';
import { formatCount, formatNumber } from '@/lib/format';
import type { IssueFilters, TagFilter } from '@/lib/issue-filters';
import {
    addTagFilter,
    DEFAULT_ISSUE_FILTERS,
    hasTagFilter,
    issueFiltersHref,
    MAX_TAG_FILTERS,
} from '@/lib/issue-filters';
import { shortRelease } from '@/lib/release';
import { TOUCH } from '@/lib/touch';
import type { TagSummary as TagSummaryData } from '@/types/issues';

/** The page shows this many tags. A button shows the others. */
const FIRST_TAGS = 8;
/** The server starts at the newest event, and stops after this many events. */
const COUNTED_EVENTS = 5000;
/** It also stops after this many tags. */
const COUNTED_TAGS = 50_000;

type TagSummaryProps = {
    tags: TagSummaryData[];
    /** The number of tags that the server does not send. */
    omitted?: number;
    /** The path of the issue list of the project. */
    issuesPath: string;
    /** The filters that a value link adds its tag to. */
    filters?: IssueFilters;
    /** The events of the issue. If the counts can leave out some, a text says so. */
    events?: number;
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
    tag: string;
    value: TagSummaryData['values'][number];
    /** Null when the value has no link. */
    href: string | null;
    /** The id of the text that tells why the value has no link. */
    describedBy?: string;
};

function TagValueRow({ tag, value, href, describedBy }: TagValueRowProps) {
    // text-xs is 16 px high. With py-3 a touch target is 40 px high.
    const style = 'min-w-0 flex-1 truncate py-1 font-mono pointer-coarse:py-3';

    const text = shortRelease(value.value);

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
                        className={`${style} text-muted-foreground`}
                    >
                        {text}
                    </span>
                ) : (
                    <Link
                        href={href}
                        title={`Show the issues with ${tag}: ${value.value}`}
                        className={`${style} rounded-sm text-foreground underline-offset-2 focus-ring hover:underline`}
                    >
                        {text}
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
    omitted = 0,
    issuesPath,
    filters = DEFAULT_ISSUE_FILTERS,
    events = 0,
}: TagSummaryProps) {
    const id = useId();
    const limitId = `${id}-limit`;
    const atLimit = filters.tags.length >= MAX_TAG_FILTERS;
    const [all, setAll] = useState(false);
    // An event has each key one time at most.
    const most = events * (tags.length + omitted);
    const isLimited = events > COUNTED_EVENTS || most > COUNTED_TAGS;

    return (
        <section
            aria-labelledby={`${id}-title`}
            className="flex min-w-0 flex-col gap-4"
        >
            <header className="flex flex-col gap-1">
                <div className="flex flex-wrap items-baseline justify-between gap-x-2">
                    <h2
                        id={`${id}-title`}
                        className="text-base font-semibold text-foreground"
                    >
                        Tags
                    </h2>
                    {isLimited && (
                        <p className="text-xs text-muted-foreground">
                            Newest events, at most{' '}
                            {formatNumber(COUNTED_EVENTS)}
                        </p>
                    )}
                </div>
                {atLimit && (
                    <p id={limitId} className="mt-2 text-sm text-body">
                        You can filter by {MAX_TAG_FILTERS} tags at most. Remove
                        a tag filter to add another.
                    </p>
                )}
            </header>

            {tags.length === 0 ? (
                <p className="text-sm text-muted-foreground">No tags.</p>
            ) : (
                <div
                    id={`${id}-list`}
                    className="grid gap-x-8 gap-y-5 md:grid-cols-2 xl:grid-cols-1"
                >
                    {(all ? tags : tags.slice(0, FIRST_TAGS)).map(
                        (tag, index) => (
                            <div key={tag.key} className="min-w-0">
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
                                                tag={tag.key}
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
                                                tag={tag.key}
                                                value={item}
                                                href={null}
                                            />
                                        ),
                                    )}
                                </ul>
                            </div>
                        ),
                    )}
                </div>
            )}
            {tags.length > FIRST_TAGS && (
                <Button
                    variant="outline"
                    size="sm"
                    aria-expanded={all}
                    aria-controls={`${id}-list`}
                    onClick={() => setAll(!all)}
                    className={`self-start ${TOUCH}`}
                >
                    {all
                        ? `Show ${FIRST_TAGS} tags`
                        : `Show all ${tags.length} tags`}
                </Button>
            )}
            {omitted > 0 && (
                <p className="text-sm text-muted-foreground">
                    {omitted === 1
                        ? 'The events have 1 more tag. The page does not show it.'
                        : `The events have ${formatNumber(omitted)} more tags. The page does not show them.`}
                </p>
            )}
        </section>
    );
}
