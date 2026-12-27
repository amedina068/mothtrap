import { Tag, X } from 'lucide-react';
import type { RefObject } from 'react';
import { useEffect, useRef } from 'react';

import { Button } from '@/components/ui/button';
import type { IssueFilters } from '@/lib/issue-filters';
import {
    hasActiveFilters,
    ISSUE_SEEN_LABELS,
    MAX_TAG_FILTERS,
    removeTagFilter,
    toLocalTime,
    withIssueFilters,
    withoutFilters,
} from '@/lib/issue-filters';
import type { Member } from '@/types/members';

export type FilterChip = {
    key: string;
    name: string;
    value: string;
    /** The text after "Remove the", for example "filter release: 1.2.0". */
    removeLabel: string;
    isTag: boolean;
    without: IssueFilters;
};

/** The text of the assignee chip. */
function assigneeName(value: string, members: Member[] | undefined): string {
    if (value === 'me') {
        return 'me';
    }

    if (value === 'none') {
        return 'nobody';
    }

    return (
        members?.find((member) => String(member.id) === value)?.name ?? value
    );
}

/** The time of a chip: the time of the browser, as the field of the range. */
function timeName(value: string): string {
    return value.length === 10
        ? value
        : toLocalTime(value).replace('T', ' ') || value;
}

/**
 * The active filters with no search, in the order of the chips. `urlPath` is
 * the path that the search of the URL compares.
 */
export function chipsOf(
    filters: IssueFilters,
    members?: Member[],
    urlPath?: string,
): FilterChip[] {
    const chips: FilterChip[] = [];

    for (const name of ['level', 'environment', 'release'] as const) {
        const value = filters[name];

        if (value !== null) {
            chips.push({
                key: name,
                name,
                value,
                removeLabel: `filter ${name}: ${value}`,
                isTag: false,
                without: withIssueFilters(filters, { [name]: null }),
            });
        }
    }

    const others = [
        { key: 'user', name: 'user', value: filters.user },
        {
            key: 'url',
            name: 'URL',
            value: filters.url === null ? null : urlPath || filters.url,
        },
        {
            key: 'assignee',
            name: 'assignee',
            value:
                filters.assignee === null
                    ? null
                    : assigneeName(filters.assignee, members),
        },
        {
            key: 'seen',
            name: 'seen',
            value:
                filters.seen === null ? null : ISSUE_SEEN_LABELS[filters.seen],
        },
        { key: 'from', name: 'from', value: filters.from },
        { key: 'to', name: 'to', value: filters.to },
    ] as const;

    for (const { key, name, value } of others) {
        if (value !== null) {
            const shown =
                key === 'from' || key === 'to' ? timeName(value) : value;
            chips.push({
                key,
                name,
                value: shown,
                removeLabel: `filter ${name}: ${shown}`,
                isTag: false,
                without: withIssueFilters(filters, { [key]: null }),
            });
        }
    }

    for (const tag of filters.tags) {
        chips.push({
            key: `tag:${tag.key}:${tag.value}`,
            name: tag.key,
            value: tag.value,
            removeLabel: `tag filter ${tag.key}: ${tag.value}`,
            isTag: true,
            without: removeTagFilter(filters, tag),
        });
    }

    return chips;
}

/**
 * One text for the chips and the search. The search has no chip, but
 * "Clear the filters" can remove it.
 */
function keysOf(filters: IssueFilters): string {
    return [filters.query, ...chipsOf(filters).map((chip) => chip.key)].join(
        '\n',
    );
}

type PendingFocus = { index: number; keys: string };

type FilterChipsProps = {
    filters: IssueFilters;
    onChange: (next: IssueFilters) => void;
    /** The names of the assignee choices. */
    members?: Member[];
    /** Gets the focus when no chip is left to focus. */
    fallbackFocus: RefObject<HTMLElement | null>;
    /** False when the empty list already offers "Clear the filters". */
    showClear?: boolean;
    /** The path that the search of the URL compares. */
    urlPath?: string;
};

/**
 * The active filters as chips. Each chip has a remove button. When a chip
 * goes away, the focus moves to the next chip, so a keyboard user does not
 * lose the place. Tag text renders as text.
 */
export function FilterChips({
    filters,
    onChange,
    members,
    fallbackFocus,
    showClear = true,
    urlPath,
}: FilterChipsProps) {
    const chipKeys = keysOf(filters);
    const list = useRef<HTMLUListElement>(null);
    // The index of the removed chip and the chips that the removal gives.
    const focusAfterRemove = useRef<PendingFocus | null>(null);

    useEffect(() => {
        const pending = focusAfterRemove.current;

        if (pending === null) {
            return;
        }

        // The chips change once. If they are not the chips that the
        // removal gives, the removal did not land: drop the focus move.
        focusAfterRemove.current = null;

        if (chipKeys !== pending.keys) {
            return;
        }

        const index = pending.index;
        const buttons =
            list.current?.querySelectorAll<HTMLButtonElement>(
                'button[data-remove]',
            ) ?? [];
        const next = buttons[Math.min(index, buttons.length - 1)];

        (next ?? fallbackFocus.current)?.focus();
    }, [chipKeys, fallbackFocus]);

    function remove(index: number, next: IssueFilters): void {
        focusAfterRemove.current = { index, keys: keysOf(next) };
        onChange(next);
    }

    if (!hasActiveFilters(filters)) {
        return null;
    }

    const chips = chipsOf(filters, members, urlPath);

    return (
        <div className="flex min-w-0 flex-col gap-2">
            <div className="flex min-w-0 flex-wrap items-center gap-2">
                {chips.length > 0 && (
                    <ul
                        ref={list}
                        aria-label="Active filters"
                        className="flex min-w-0 flex-wrap gap-2"
                    >
                        {chips.map((chip, index) => (
                            <li
                                key={chip.key}
                                className="flex h-8 max-w-full min-w-0 items-center gap-1 rounded-full bg-secondary pr-1 pl-3 text-sm text-secondary-foreground pointer-coarse:h-10"
                            >
                                {chip.isTag && (
                                    <Tag
                                        aria-hidden="true"
                                        className="size-3.5 shrink-0 text-muted-foreground"
                                    />
                                )}
                                <span className="shrink-0 text-muted-foreground">
                                    {chip.name}:
                                </span>
                                <span
                                    title={chip.value}
                                    className="min-w-0 truncate font-medium"
                                >
                                    {chip.value}
                                </span>
                                <button
                                    type="button"
                                    data-remove
                                    aria-label={`Remove the ${chip.removeLabel}`}
                                    className="flex size-6 shrink-0 items-center justify-center rounded-full text-muted-foreground focus-ring transition-colors outline-none hover:bg-foreground/10 hover:text-foreground pointer-coarse:size-10"
                                    onClick={() => remove(index, chip.without)}
                                >
                                    <X
                                        aria-hidden="true"
                                        className="size-3.5"
                                    />
                                </button>
                            </li>
                        ))}
                    </ul>
                )}
                {showClear && (
                    <Button
                        variant="ghost"
                        size="sm"
                        className="pointer-coarse:h-10"
                        onClick={() => remove(0, withoutFilters(filters))}
                    >
                        Clear the filters
                    </Button>
                )}
            </div>
            {filters.tags.length >= MAX_TAG_FILTERS && (
                <p className="text-sm text-muted-foreground">
                    You can filter by {MAX_TAG_FILTERS} tags at most. Remove a
                    tag to filter by another.
                </p>
            )}
        </div>
    );
}
