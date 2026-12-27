import { describe, expect, it } from 'vitest';

import {
    activeFilterCount,
    addTagFilter,
    applySearch,
    DEFAULT_ISSUE_FILTERS,
    hasActiveFilters,
    hasTagFilter,
    issueFiltersHref,
    parseIssueFilters,
    parseSearch,
    removeTagFilter,
    serializeIssueFilters,
    withIssueFilters,
    withoutFilters,
    withPage,
} from '@/lib/issue-filters';

// Each URL is in the canonical form, so serialize(parse(url)) gives it back.
const canonical: [string, string][] = [
    ['the defaults', ''],
    ['one status', 'status=resolved'],
    [
        'every scalar filter',
        'status=all&level=error&environment=production&release=web@1.2.0&sort=events&page=3',
    ],
    ['one tag', 'tag[]=browser:Chrome'],
    [
        'three tags, a colon in a tag value',
        'tag[]=url:http://example.com/a&tag[]=os:Linux&tag[]=browser:Chrome',
    ],
    ['a space', 'query=a%20b'],
    ['a literal plus', 'query=c%2B%2B'],
    ['a percent sign', 'query=100%25'],
    ['an apostrophe', 'query=it%27s'],
    ['an ampersand', 'release=1.0%26beta'],
    ['unicode', 'tag[]=user:%E6%97%A5%E6%9C%AC&query=caf%C3%A9'],
    [
        'tags with the search and the page',
        'environment=staging&tag[]=os:Linux&query=timeout&page=2',
    ],
];

// Each input is not canonical. Parse and serialize give the canonical form.
const normalized: [string, string, string][] = [
    ['a plus as a space', '?query=a+b', 'query=a%20b'],
    ['%20 as a space', 'query=a%20b', 'query=a%20b'],
    [
        'the param order',
        'sort=events&status=resolved',
        'status=resolved&sort=events',
    ],
    ['the default values', 'status=unresolved&sort=last_seen&page=1', ''],
    [
        'a repeated key keeps the last value',
        'status=resolved&status=muted',
        'status=muted',
    ],
    [
        'a repeated level keeps the last value',
        'level=error&level=fatal',
        'level=fatal',
    ],
    ['the level critical', 'level=critical', 'level=critical'],
    [
        'an unknown param',
        'since=2026-12-12T10:00:00Z&foo=bar&status=muted',
        'status=muted',
    ],
    ['empty values', 'query=&environment=&release=&tag[]=', ''],
    ['a blank value', 'query=%20%20', ''],
    [
        'a value with spaces around it',
        'environment=%20prod%20',
        'environment=prod',
    ],
    [
        'bad enum values and a zero page',
        'status=bogus&level=loud&sort=random&page=0',
        '',
    ],
    ['a page that is not a number', 'page=abc', ''],
    ['a negative page', 'page=-2', ''],
    ['a page with a fraction', 'page=2.5', ''],
    [
        'a fourth tag (dropped, the order stays)',
        'tag[]=b:2&tag[]=a:1&tag[]=c:3&tag[]=d:4',
        'tag[]=b:2&tag[]=a:1&tag[]=c:3',
    ],
    [
        'encoded brackets and colon',
        'tag%5B%5D=browser%3AChrome',
        'tag[]=browser:Chrome',
    ],
    ['a tag without brackets', 'tag=browser:Chrome', 'tag[]=browser:Chrome'],
    [
        'tags without a key or a value',
        'tag[]=nocolon&tag[]=:value&tag[]=key:',
        '',
    ],
    ['a repeated tag', 'tag[]=a:1&tag[]=a:1&tag[]=b:2', 'tag[]=a:1&tag[]=b:2'],
    [
        'a tag with spaces around it',
        'tag[]=%20browser%20:%20Chrome',
        'tag[]=browser:Chrome',
    ],
    ['a raw apostrophe', "query=it's", 'query=it%27s'],
    ['raw unicode', 'query=café', 'query=caf%C3%A9'],
    [
        'a path and a hash',
        '/projects/1/issues?status=muted#top',
        'status=muted',
    ],
];

describe('parseIssueFilters and serializeIssueFilters', () => {
    it.each(canonical)('round-trips %s', (_name, url) => {
        expect(serializeIssueFilters(parseIssueFilters(url))).toBe(url);
    });

    it.each(normalized)('makes %s canonical', (_name, input, expected) => {
        const output = serializeIssueFilters(parseIssueFilters(input));

        expect(output).toBe(expected);
        expect(serializeIssueFilters(parseIssueFilters(output))).toBe(output);
    });

    it('parses every filter into its type', () => {
        expect(
            parseIssueFilters(
                'status=all&level=error&environment=production&release=web@1.2.0&tag[]=url:http://example.com/a&query=a+b&sort=users&page=4',
            ),
        ).toEqual({
            status: 'all',
            level: 'error',
            environment: 'production',
            release: 'web@1.2.0',
            tags: [{ key: 'url', value: 'http://example.com/a' }],
            query: 'a b',
            user: null,
            url: null,
            assignee: null,
            seen: null,
            from: null,
            to: null,
            sort: 'users',
            page: 4,
        });
    });

    it('keeps the search filters in the URL, in their order', () => {
        const url =
            'query=timeout&user=ana@example.com&url=/checkout&assignee=me&seen=24h';

        expect(serializeIssueFilters(parseIssueFilters(url))).toBe(url);
        expect(parseIssueFilters('assignee=ana&seen=2d')).toEqual(
            DEFAULT_ISSUE_FILTERS,
        );
    });

    const nothing = {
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

    it('splits the filters of the search text from its words', () => {
        expect(
            parseSearch(
                'timeout user:ana@example.com url:/checkout tenant:acme',
            ),
        ).toEqual({
            ...nothing,
            user: 'ana@example.com',
            url: '/checkout',
            tags: [{ key: 'tenant', value: 'acme' }],
            query: 'timeout',
        });

        for (const text of [
            'App\\Jobs\\Send::handle',
            'Error: not found',
            'std::io',
            'shop@2.4.0',
        ]) {
            expect(parseSearch(text).query, text).not.toBeNull();
        }
    });

    it('sends each known key to its filter, in any case of the key', () => {
        expect(
            parseSearch(
                'Level:Error IS:resolved Email:ana@example.com env:staging release:shop@2 assignee:nobody Tenant:acme',
            ),
        ).toEqual({
            ...nothing,
            level: 'error',
            status: 'resolved',
            user: 'ana@example.com',
            environment: 'staging',
            release: 'shop@2',
            assignee: 'none',
            tags: [{ key: 'Tenant', value: 'acme' }],
        });
        expect(parseSearch('plan:"pro plus" environment:\'eu 1\'')).toEqual({
            ...nothing,
            environment: 'eu 1',
            tags: [{ key: 'plan', value: 'pro plus' }],
        });
    });

    it('tells why a filter is not accepted', () => {
        const parts = parseSearch('level:loud status:closed assignee:ana x');

        expect(parts.rejected.map((rejected) => rejected.token)).toEqual([
            'level:loud',
            'status:closed',
            'assignee:ana',
        ]);
        expect(parts.query).toBe('x');

        const full = withIssueFilters(DEFAULT_ISSUE_FILTERS, {
            tags: ['a', 'b', 'c'].map((key) => ({ key, value: '1' })),
        });
        const applied = applySearch(full, parseSearch('d:4'));

        expect(applied.next).toBeNull();
        expect(applied.rejected).toEqual([
            {
                token: 'd:4',
                reason: 'You can filter by 3 tags at most. Remove a tag first.',
            },
        ]);
    });

    it('takes an email address or a URL with no key as its filter', () => {
        expect(parseSearch(' "ana@example.com" ')).toEqual({
            ...nothing,
            user: 'ana@example.com',
            guess: { filter: 'user', text: 'ana@example.com' },
        });

        for (const [text, url] of [
            ['/checkout', '/checkout'],
            ['https://shop.example.com/pay', 'https://shop.example.com/pay'],
            ['shop.example.com/checkout', 'https://shop.example.com/checkout'],
        ]) {
            expect(parseSearch(text), text).toEqual({
                ...nothing,
                url,
                guess: { filter: 'url', text },
            });
        }

        expect(parseSearch('"payment failed"').query).toBe('payment failed');
        expect(parseSearch('42').query).toBe('42');
    });

    it('reads the indexed tag keys of the URL that the server sends back', () => {
        // Laravel normalizes the query of the page URL: `tag[]` becomes
        // `tag[0]`, encoded, and the keys are sorted.
        expect(
            parseIssueFilters(
                '/projects/1/issues?query=a&tag%5B0%5D=os%3ALinux&tag%5B1%5D=browser%3AChrome',
            ).tags,
        ).toEqual([
            { key: 'os', value: 'Linux' },
            { key: 'browser', value: 'Chrome' },
        ]);
    });

    it('parses an empty string into the defaults', () => {
        expect(parseIssueFilters('')).toEqual(DEFAULT_ISSUE_FILTERS);
    });

    it('drops a tag key over 64 and a tag value over 200 characters', () => {
        const key = 'k'.repeat(64);
        const value = 'v'.repeat(200);

        expect(
            parseIssueFilters(
                `tag[]=${key}:${value}&tag[]=${key}k:1&tag[]=a:${value}v`,
            ).tags,
        ).toEqual([{ key, value }]);
    });
});

describe('the filter changes', () => {
    const onPage3 = parseIssueFilters('status=resolved&page=3');

    it('resets the page to 1 when a filter changes', () => {
        expect(
            serializeIssueFilters(
                withIssueFilters(onPage3, { level: 'fatal' }),
            ),
        ).toBe('status=resolved&level=fatal');
    });

    it('keeps the filters when the page changes', () => {
        expect(serializeIssueFilters(withPage(onPage3, 5))).toBe(
            'status=resolved&page=5',
        );
    });

    it('adds a tag at the end and resets the page', () => {
        const next = addTagFilter(parseIssueFilters('tag[]=a:1&page=2'), {
            key: 'url',
            value: 'http://example.com',
        });

        expect(serializeIssueFilters(next)).toBe(
            'tag[]=a:1&tag[]=url:http://example.com',
        );
    });

    it('does not add a fourth tag or a repeated tag', () => {
        const full = parseIssueFilters('tag[]=a:1&tag[]=b:2&tag[]=c:3');
        const one = parseIssueFilters('tag[]=a:1');

        expect(addTagFilter(full, { key: 'd', value: '4' })).toBe(full);
        expect(addTagFilter(one, { key: 'a', value: '1' })).toBe(one);
    });

    it('splits a tag at the first colon, so a value can contain a colon', () => {
        expect(parseIssueFilters('tag[]=url:http://example.com').tags).toEqual([
            { key: 'url', value: 'http://example.com' },
        ]);
    });

    it('tells if a tag is already a filter', () => {
        const filters = parseIssueFilters('tag[]=a:1');

        expect(hasTagFilter(filters, { key: 'a', value: '1' })).toBe(true);
        expect(hasTagFilter(filters, { key: 'a', value: '2' })).toBe(false);
    });

    it('removes a tag and resets the page', () => {
        const filters = parseIssueFilters('tag[]=a:1&tag[]=b:2&page=4');

        expect(
            serializeIssueFilters(
                removeTagFilter(filters, { key: 'a', value: '1' }),
            ),
        ).toBe('tag[]=b:2');
    });

    it('builds a link with the path', () => {
        expect(
            issueFiltersHref('/projects/1/issues', DEFAULT_ISSUE_FILTERS),
        ).toBe('/projects/1/issues');
        expect(
            issueFiltersHref(
                '/projects/1/issues',
                parseIssueFilters('status=muted'),
            ),
        ).toBe('/projects/1/issues?status=muted');
    });
});

describe('active filters', () => {
    it('counts the level, the environment, the release, the tags and the search as filters', () => {
        expect(hasActiveFilters(DEFAULT_ISSUE_FILTERS)).toBe(false);

        for (const search of [
            'level=error',
            'environment=production',
            'release=2026.12.1',
            'tag[]=os:linux',
            'query=checkout',
        ]) {
            expect(hasActiveFilters(parseIssueFilters(search)), search).toBe(
                true,
            );
        }
    });

    it('counts the filters of the sheet and the tags, not the search', () => {
        expect(activeFilterCount(DEFAULT_ISSUE_FILTERS)).toBe(0);
        expect(
            activeFilterCount(
                withIssueFilters(DEFAULT_ISSUE_FILTERS, {
                    level: 'fatal',
                    release: '1.2.0',
                    tags: [
                        { key: 'os', value: 'Linux' },
                        { key: 'browser', value: 'Chrome' },
                    ],
                    query: 'redis',
                    status: 'all',
                }),
            ),
        ).toBe(4);
    });

    it('does not count the status, the sort or the page as a filter', () => {
        expect(
            hasActiveFilters(
                parseIssueFilters('status=muted&sort=events&page=3'),
            ),
        ).toBe(false);
    });

    it('removes every filter, keeps the status and the sort, and resets the page', () => {
        const filters = parseIssueFilters(
            'status=muted&level=error&environment=production&release=2026.12.1&tag[]=os:linux&query=checkout&sort=events&page=3',
        );

        expect(serializeIssueFilters(withoutFilters(filters))).toBe(
            'status=muted&sort=events',
        );
    });
});
