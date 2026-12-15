import type { Level } from '@/types/issues';

/**
 * The filters of the issue list. The URL owns them, and this module is the
 * only code that reads or writes them in a query string.
 *
 * The canonical form of the query string:
 *
 * - The keys come in this order: status, level, environment, release,
 *   tag[], query, sort, page.
 * - A default value is absent (status unresolved, sort last_seen, page 1).
 * - An empty value, an unknown key and a bad value are absent.
 * - A repeated key keeps the last value, as PHP does.
 * - Each tag is `tag[]=key:value`. The first 3 valid tags stay in the order
 *   of the URL. A fourth tag and a repeated tag are dropped. The parse also
 *   reads `tag[0]`, the form of the page URL that the server sends back.
 * - A space is `%20`. The characters `:`, `/` and `@` are not encoded.
 *
 * So `serializeIssueFilters(parseIssueFilters(url)) === url` is true for a
 * canonical url. A change to a filter puts the page back to 1.
 */

export const ISSUE_STATUS_FILTERS = [
    'unresolved',
    'resolved',
    'muted',
    'all',
] as const;
export type IssueStatusFilter = (typeof ISSUE_STATUS_FILTERS)[number];

export const ISSUE_STATUS_LABELS: Record<IssueStatusFilter, string> = {
    unresolved: 'Unresolved',
    resolved: 'Resolved',
    muted: 'Muted',
    all: 'All',
};

export const ISSUE_SORTS = [
    'last_seen',
    'first_seen',
    'events',
    'users',
] as const;
export type IssueSort = (typeof ISSUE_SORTS)[number];

export const ISSUE_SORT_LABELS: Record<IssueSort, string> = {
    last_seen: 'Last seen',
    first_seen: 'First seen',
    events: 'Events',
    users: 'Users',
};

/** The levels, most severe first, with the label of the level filter. */
export const ISSUE_LEVEL_LABELS: Record<Level, string> = {
    fatal: 'Fatal',
    critical: 'Critical',
    error: 'Error',
    warning: 'Warning',
    info: 'Info',
    debug: 'Debug',
};

export const ISSUE_LEVELS = Object.keys(ISSUE_LEVEL_LABELS) as Level[];

/** The server limits of the `key:value` tag search. */
export const MAX_TAG_FILTERS = 3;
const MAX_TAG_KEY = 64;
const MAX_TAG_VALUE = 200;

export type TagFilter = { key: string; value: string };

export type IssueFilters = {
    status: IssueStatusFilter;
    level: Level | null;
    environment: string | null;
    release: string | null;
    tags: TagFilter[];
    query: string | null;
    sort: IssueSort;
    page: number;
};

export const DEFAULT_ISSUE_FILTERS: Readonly<IssueFilters> = Object.freeze({
    status: 'unresolved',
    level: null,
    environment: null,
    release: null,
    tags: [],
    query: null,
    sort: 'last_seen',
    page: 1,
});

function oneOf<T extends string>(
    values: readonly T[],
    value: string | null,
): T | null {
    return values.find((item) => item === value) ?? null;
}

function sameTag(a: TagFilter, b: TagFilter): boolean {
    return a.key === b.key && a.value === b.value;
}

export function hasTagFilter(filters: IssueFilters, tag: TagFilter): boolean {
    return filters.tags.some((other) => sameTag(other, tag));
}

function parseTag(raw: string): TagFilter | null {
    const colon = raw.indexOf(':');
    const key = raw.slice(0, colon).trim();
    const value = raw.slice(colon + 1).trim();

    if (colon < 0 || key === '' || value === '') {
        return null;
    }

    if (key.length > MAX_TAG_KEY || value.length > MAX_TAG_VALUE) {
        return null;
    }

    return { key, value };
}

/** Accepts a query string, with or without `?`, or a path with a query. */
export function parseIssueFilters(search: string): IssueFilters {
    const withoutHash = search.split('#')[0];
    const start = withoutHash.indexOf('?');
    const params = new URLSearchParams(
        start < 0 ? withoutHash : withoutHash.slice(start + 1),
    );

    const text = (key: string): string | null => {
        const value = params.getAll(key).at(-1)?.trim() ?? '';

        return value === '' ? null : value;
    };

    const tags: TagFilter[] = [];

    for (const [key, raw] of params) {
        // Laravel sends the page URL back with `tag[0]`, `tag[1]`.
        const tag = /^tag(\[\d*\])?$/.test(key) ? parseTag(raw) : null;

        if (
            tag !== null &&
            tags.length < MAX_TAG_FILTERS &&
            !tags.some((other) => sameTag(other, tag))
        ) {
            tags.push(tag);
        }
    }

    const page = text('page');

    return {
        status: oneOf(ISSUE_STATUS_FILTERS, text('status')) ?? 'unresolved',
        level: oneOf(ISSUE_LEVELS, text('level')),
        environment: text('environment'),
        release: text('release'),
        tags,
        query: text('query'),
        sort: oneOf(ISSUE_SORTS, text('sort')) ?? 'last_seen',
        page: page !== null && /^[1-9]\d*$/.test(page) ? Number(page) : 1,
    };
}

function encode(value: string): string {
    // URL() encodes an apostrophe, so the canonical form does too.
    return encodeURIComponent(value)
        .replaceAll("'", '%27')
        .replaceAll('%3A', ':')
        .replaceAll('%2F', '/')
        .replaceAll('%40', '@');
}

/** Returns the canonical query string without `?`. */
export function serializeIssueFilters(filters: IssueFilters): string {
    const pairs: [string, string | null][] = [
        ['status', filters.status === 'unresolved' ? null : filters.status],
        ['level', filters.level],
        ['environment', filters.environment],
        ['release', filters.release],
        ...filters.tags.map((tag): [string, string] => [
            'tag[]',
            `${tag.key}:${tag.value}`,
        ]),
        ['query', filters.query],
        ['sort', filters.sort === 'last_seen' ? null : filters.sort],
        ['page', filters.page > 1 ? String(filters.page) : null],
    ];

    return pairs
        .filter((pair): pair is [string, string] => pair[1] !== null)
        .map(([key, value]) => `${key}=${encode(value)}`)
        .join('&');
}

export function issueFiltersHref(path: string, filters: IssueFilters): string {
    const search = serializeIssueFilters(filters);

    return search === '' ? path : `${path}?${search}`;
}

/** Changes one or more filters and puts the page back to 1. */
export function withIssueFilters(
    filters: IssueFilters,
    changes: Partial<Omit<IssueFilters, 'page'>>,
): IssueFilters {
    return { ...filters, ...changes, page: 1 };
}

/**
 * The keys that narrow the list. The status, the sort and the page are not
 * filters: "Clear the filters" keeps them.
 */
const FILTER_KEYS = [
    'level',
    'environment',
    'release',
    'tags',
    'query',
] as const satisfies readonly (keyof IssueFilters)[];

/** True when a filter has a value that is not its default. */
export function hasActiveFilters(filters: IssueFilters): boolean {
    return FILTER_KEYS.some((key) =>
        key === 'tags'
            ? filters.tags.length > 0
            : filters[key] !== DEFAULT_ISSUE_FILTERS[key],
    );
}

/**
 * The number of active level, environment, release and tag filters. The
 * search is not counted: it has its own input.
 */
export function activeFilterCount(filters: IssueFilters): number {
    return (
        [filters.level, filters.environment, filters.release].filter(
            (value) => value !== null,
        ).length + filters.tags.length
    );
}

/** Puts each filter back to its default and the page back to 1. */
export function withoutFilters(filters: IssueFilters): IssueFilters {
    return withIssueFilters(filters, {
        level: DEFAULT_ISSUE_FILTERS.level,
        environment: DEFAULT_ISSUE_FILTERS.environment,
        release: DEFAULT_ISSUE_FILTERS.release,
        tags: [],
        query: DEFAULT_ISSUE_FILTERS.query,
    } satisfies Pick<IssueFilters, (typeof FILTER_KEYS)[number]>);
}

export function withPage(filters: IssueFilters, page: number): IssueFilters {
    return { ...filters, page };
}

/**
 * Adds a tag at the end. Returns the same object when the tag is already
 * there or when 3 tags exist, so the caller can tell the user the limit.
 */
export function addTagFilter(
    filters: IssueFilters,
    tag: TagFilter,
): IssueFilters {
    if (filters.tags.length >= MAX_TAG_FILTERS || hasTagFilter(filters, tag)) {
        return filters;
    }

    return withIssueFilters(filters, { tags: [...filters.tags, tag] });
}

export function removeTagFilter(
    filters: IssueFilters,
    tag: TagFilter,
): IssueFilters {
    return withIssueFilters(filters, {
        tags: filters.tags.filter((other) => !sameTag(other, tag)),
    });
}
