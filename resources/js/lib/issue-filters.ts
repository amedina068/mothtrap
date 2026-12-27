import type { Level } from '@/types/issues';

/**
 * The filters of the issue list. The URL owns them, and this module is the
 * only code that reads or writes them in a query string.
 *
 * The canonical form of the query string:
 *
 * - The keys come in this order: status, level, environment, release,
 *   tag[], query, user, url, assignee, seen, from, to, sort, page.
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

export const ISSUE_SEEN = ['1h', '24h', '7d', '14d'] as const;
export type IssueSeen = (typeof ISSUE_SEEN)[number];

export const ISSUE_SEEN_LABELS: Record<IssueSeen, string> = {
    '1h': 'Last hour',
    '24h': 'Last 24 hours',
    '7d': 'Last 7 days',
    '14d': 'Last 14 days',
};

/**
 * The URL has a range in UTC, and the page shows the time of the browser.
 * The result is the value of a `datetime-local` input, or an empty text.
 */
export function toLocalTime(utc: string | null): string {
    if (utc === null) {
        return '';
    }

    const time = new Date(`${utc.length === 10 ? `${utc}T00:00` : utc}Z`);

    if (Number.isNaN(time.getTime())) {
        return '';
    }

    const offset = time.getTimezoneOffset() * 60_000;

    return new Date(time.getTime() - offset).toISOString().slice(0, 16);
}

/** The UTC value of a `datetime-local` input, or null for no time. */
export function toUtcTime(local: string): string | null {
    const time = new Date(local);

    return local === '' || Number.isNaN(time.getTime())
        ? null
        : time.toISOString().slice(0, 16);
}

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
    /** The id, the username or the email of a user of the app. */
    user: string | null;
    /** The start of the path of the request, or a full URL. */
    url: string | null;
    /** `me`, `none` or the id of a member. */
    assignee: string | null;
    seen: IssueSeen | null;
    /** The start and the end of a time range in UTC, `YYYY-MM-DDTHH:MM`. */
    from: string | null;
    to: string | null;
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
    user: null,
    url: null,
    assignee: null,
    seen: null,
    from: null,
    to: null,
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
    const assignee = text('assignee');

    return {
        status: oneOf(ISSUE_STATUS_FILTERS, text('status')) ?? 'unresolved',
        level: oneOf(ISSUE_LEVELS, text('level')),
        environment: text('environment'),
        release: text('release'),
        tags,
        query: text('query'),
        user: text('user'),
        url: text('url'),
        assignee:
            assignee !== null && /^(me|none|[1-9]\d*)$/.test(assignee)
                ? assignee
                : null,
        seen: oneOf(ISSUE_SEEN, text('seen')),
        from: text('from'),
        to: text('to'),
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
        ['user', filters.user],
        ['url', filters.url],
        ['assignee', filters.assignee],
        ['seen', filters.seen],
        ['from', filters.from],
        ['to', filters.to],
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
    'user',
    'url',
    'assignee',
    'seen',
    'from',
    'to',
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
 * The number of active filters. The search is not counted: it has its own
 * input.
 */
export function activeFilterCount(filters: IssueFilters): number {
    return (
        [
            filters.level,
            filters.environment,
            filters.release,
            filters.user,
            filters.url,
            filters.assignee,
            filters.seen,
            filters.from ?? filters.to,
        ].filter((value) => value !== null).length + filters.tags.length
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
        user: null,
        url: null,
        assignee: null,
        seen: null,
        from: null,
        to: null,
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

/** A part of the search text that is a filter, for example `user:42`. */
const FILTER_TOKEN =
    /(^|\s)([a-z][a-z0-9_.-]*):("[^"]*"|'[^']*'|[^\s:/"'][^\s]*|\/(?!\/)[^\s]*)/gi;

/** A text that is one email address, with a domain: `shop@2.4.0` is not one. */
const EMAIL_TEXT = /^[^\s@/:]+@[^\s@/:]+\.[a-z]{2,}$/i;

/** A host with a path and no scheme, for example `shop.example.com/pay`. */
const HOST_PATH = /^([a-z0-9-]+\.)+[a-z]{2,}(:\d+)?\/\S*$/i;

/** A text that is one URL or one path. */
const URL_TEXT = /^(https?:\/\/|\/(?!\/))\S*$/i;

export type SearchRejection = {
    /** The part of the text, as the person wrote it. */
    token: string;
    reason: string;
};

export type SearchParts = {
    status: IssueStatusFilter | null;
    level: Level | null;
    environment: string | null;
    release: string | null;
    assignee: string | null;
    user: string | null;
    url: string | null;
    tags: TagFilter[];
    /** The text that is not a filter. It searches the title and the culprit. */
    query: string | null;
    /** The filters that the list does not accept. */
    rejected: SearchRejection[];
    /**
     * A text with no `key:` that is a filter: an email address or a URL.
     * The page offers to search the titles for it instead.
     */
    guess: { filter: 'user' | 'url'; text: string } | null;
};

function unquote(text: string): string {
    return /^(".*"|'.*')$/s.test(text) ? text.slice(1, -1).trim() : text;
}

/**
 * A URL with no scheme has its host first, and the server would read the
 * host as a part of the path. So it gets a scheme.
 */
function withScheme(url: string): string {
    return HOST_PATH.test(url) ? `https://${url}` : url;
}

/** Takes one `key:value` of the search text. Returns why not, or null. */
function takeToken(
    parts: SearchParts,
    key: string,
    value: string,
): string | null {
    const lower = value.toLowerCase();

    switch (key.toLowerCase()) {
        case 'level': {
            const level = oneOf(ISSUE_LEVELS, lower);
            parts.level = level ?? parts.level;

            return level
                ? null
                : `The level is one of ${ISSUE_LEVELS.join(', ')}.`;
        }
        case 'is':
        case 'status': {
            const status = oneOf(ISSUE_STATUS_FILTERS, lower);
            parts.status = status ?? parts.status;

            return status
                ? null
                : `The status is one of ${ISSUE_STATUS_FILTERS.join(', ')}.`;
        }
        case 'user':
        case 'email':
            parts.user = value;

            return null;
        case 'url':
            parts.url = withScheme(value);

            return null;
        case 'environment':
        case 'env':
            parts.environment = value;

            return null;
        case 'release':
            parts.release = value;

            return null;
        case 'assignee': {
            const assignee = lower === 'nobody' ? 'none' : lower;

            if (!/^(me|none|[1-9]\d*)$/.test(assignee)) {
                return 'The assignee is me or none. Use the Assignee filter for a member.';
            }
            parts.assignee = assignee;

            return null;
        }
        default:
            if (key.length > MAX_TAG_KEY || value.length > MAX_TAG_VALUE) {
                return `A tag has a key of ${MAX_TAG_KEY} characters and a value of ${MAX_TAG_VALUE} at most.`;
            }
            parts.tags.push({ key, value });

            return null;
    }
}

/**
 * Splits the text of the search field. A `key:value` is a filter: a known
 * key goes to its filter, and each other key is a tag. A text that is an
 * email address or a URL is a filter too. A text in quotes loses them.
 */
export function parseSearch(text: string): SearchParts {
    const parts: SearchParts = {
        status: null,
        level: null,
        environment: null,
        release: null,
        assignee: null,
        user: null,
        url: null,
        tags: [],
        query: null,
        rejected: [],
        guess: null,
    };

    const rest = text.replace(
        FILTER_TOKEN,
        (token, space: string, key: string, raw: string) => {
            const value = unquote(raw);
            const reason = value === '' ? null : takeToken(parts, key, value);

            if (reason !== null) {
                parts.rejected.push({ token: token.trim(), reason });
            }

            return value === '' ? token : space;
        },
    );
    const words = unquote(rest.replace(/\s+/g, ' ').trim());

    if (parts.user === null && EMAIL_TEXT.test(words)) {
        parts.user = words;
        parts.guess = { filter: 'user', text: words };
    } else if (
        parts.url === null &&
        (URL_TEXT.test(words) || HOST_PATH.test(words))
    ) {
        parts.url = withScheme(words);
        parts.guess = { filter: 'url', text: words };
    } else {
        parts.query = words === '' ? null : words;
    }

    return parts;
}

/** True when the text is more than a search of the titles. */
export function hasSearchFilter(parts: SearchParts): boolean {
    return (
        parts.tags.length > 0 ||
        parts.rejected.length > 0 ||
        [
            parts.status,
            parts.level,
            parts.environment,
            parts.release,
            parts.assignee,
            parts.user,
            parts.url,
        ].some((value) => value !== null)
    );
}

/**
 * Adds the filters of the search text, and takes its words as the search.
 * `rejected` has the parts that the list does not take, also a tag over the
 * limit. `next` is null when the list takes nothing of the text.
 */
export function applySearch(
    filters: IssueFilters,
    parts: SearchParts,
): { next: IssueFilters | null; rejected: SearchRejection[] } {
    const rejected = [...parts.rejected];
    let tagged = filters;

    for (const tag of parts.tags) {
        if (hasTagFilter(tagged, tag)) {
            continue;
        }

        if (tagged.tags.length >= MAX_TAG_FILTERS) {
            rejected.push({
                token: `${tag.key}:${tag.value}`,
                reason: `You can filter by ${MAX_TAG_FILTERS} tags at most. Remove a tag first.`,
            });
        }
        tagged = addTagFilter(tagged, tag);
    }

    const changes = {
        status: parts.status,
        level: parts.level,
        environment: parts.environment,
        release: parts.release,
        assignee: parts.assignee,
        user: parts.user,
        url: parts.url,
    };
    const taken = Object.fromEntries(
        Object.entries(changes).filter(([, value]) => value !== null),
    ) as Partial<Omit<IssueFilters, 'page'>>;
    const takes =
        parts.query !== null ||
        Object.keys(taken).length > 0 ||
        tagged !== filters;

    return {
        next: takes
            ? withIssueFilters(tagged, { ...taken, query: parts.query })
            : null,
        rejected,
    };
}
