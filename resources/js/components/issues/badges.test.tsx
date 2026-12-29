import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { LevelBadge } from '@/components/issues/LevelBadge';
import { Sparkline } from '@/components/issues/Sparkline';
import { StatusBadge } from '@/components/issues/StatusBadge';
import { TagSummary } from '@/components/issues/TagSummary';
import { DEFAULT_ISSUE_FILTERS, withIssueFilters } from '@/lib/issue-filters';
import type { TagSummary as TagSummaryData } from '@/types/issues';

describe('LevelBadge', () => {
    it.each([
        ['fatal', 'destructive-solid'],
        ['error', 'destructive'],
        ['warning', 'warning'],
        ['info', 'info'],
        ['debug', 'secondary'],
    ])('shows the word and an icon for %s', (level, variant) => {
        render(<LevelBadge level={level} />);

        const badge = screen.getByText(level).closest('[data-slot="badge"]');
        expect(badge).toHaveAttribute('data-variant', variant);
        expect(badge).toHaveTextContent(`Level ${level}`);
        expect(badge?.querySelector('svg')).toHaveAttribute(
            'aria-hidden',
            'true',
        );
    });

    it('shows the level critical with the style of fatal', () => {
        render(<LevelBadge level="critical" />);

        expect(
            screen.getByText('critical').closest('[data-slot="badge"]'),
        ).toHaveAttribute('data-variant', 'destructive-solid');
    });

    it('shows an unknown level with the debug style and its own word', () => {
        render(<LevelBadge level="notice" />);

        expect(
            screen.getByText('notice').closest('[data-slot="badge"]'),
        ).toHaveAttribute('data-variant', 'secondary');
    });

    it('keeps the word for screen readers when compact', () => {
        render(<LevelBadge level="error" compact />);

        expect(screen.getByText('error')).toHaveClass('sr-only');
    });
});

describe('StatusBadge', () => {
    function badge(text: string | RegExp) {
        return screen.getByText(text).closest('[data-slot="badge"]');
    }

    it('shows an unresolved issue', () => {
        render(<StatusBadge status="unresolved" />);

        expect(badge('Unresolved')).toHaveAttribute('data-variant', 'outline');
        expect(badge('Unresolved')?.querySelector('svg')).not.toBeNull();
    });

    it('shows a resolved issue', () => {
        render(<StatusBadge status="resolved" />);

        expect(badge('Resolved')).toHaveAttribute('data-variant', 'success');
    });

    it('shows the release of an issue resolved in a release', () => {
        render(<StatusBadge status="resolved" resolvedInRelease="web@1.4.2" />);

        const release = screen.getByText('web@1.4.2');
        expect(release).toHaveAttribute('title', 'web@1.4.2');
        expect(release).toHaveClass('font-mono', 'truncate');
        expect(badge(/Resolved in/)).toHaveTextContent('Resolved in web@1.4.2');
    });

    it('shows the release before the fix of an issue resolved in the next release', () => {
        render(
            <StatusBadge
                status="resolved"
                resolvedInRelease="cc-1.0.0"
                resolvedInNextRelease
            />,
        );

        expect(badge(/Resolved in/)).toHaveTextContent(
            'Resolved in the next release after cc-1.0.0',
        );
    });

    it('shows a muted issue', () => {
        render(<StatusBadge status="muted" />);

        expect(badge('Muted')).toHaveAttribute('data-variant', 'secondary');
    });

    it('shows the end of a mute in UTC', () => {
        render(
            <StatusBadge status="muted" mutedUntil="2026-12-14T09:30:00Z" />,
        );

        const time = screen.getByText('2026-12-14 09:30:00 UTC');
        expect(time.tagName).toBe('TIME');
        expect(time).toHaveAttribute('datetime', '2026-12-14T09:30:00Z');
        expect(badge(/Muted until/)).toHaveTextContent(
            'Muted until 2026-12-14 09:30:00 UTC',
        );
    });

    it('shows one "Regression" badge in place of "Unresolved" for a regressed issue', () => {
        render(<StatusBadge status="unresolved" regression />);

        expect(screen.queryByText('Unresolved')).not.toBeInTheDocument();
        expect(screen.getAllByText('Regression')).toHaveLength(1);
        expect(badge('Regression')?.querySelector('svg')).not.toBeNull();
    });

    it('shows a regression with a style that no level and no other state has', () => {
        render(
            <>
                <StatusBadge status="unresolved" regression />
                {['fatal', 'critical', 'error', 'warning', 'info', 'debug'].map(
                    (level) => (
                        <LevelBadge key={level} level={level} />
                    ),
                )}
                <StatusBadge status="unresolved" />
                <StatusBadge status="resolved" />
                <StatusBadge status="muted" />
            </>,
        );
        const fill = (element: Element) =>
            [...element.classList].filter((name) => name.startsWith('bg-'));
        const [regression, ...others] = document.querySelectorAll(
            '[data-slot="badge"]',
        );

        expect(others).toHaveLength(9);
        for (const other of others) {
            expect(fill(other)).not.toEqual(fill(regression));
        }
    });

    it('shows no regression mark when the issue is not unresolved', () => {
        render(<StatusBadge status="resolved" regression />);

        expect(screen.queryByText('Regression')).not.toBeInTheDocument();
    });
});

describe('Sparkline', () => {
    it('names the total and the busiest hour', () => {
        render(<Sparkline values={[0, 2, 5, 0, 1]} />);

        const chart = screen.getByRole('img', {
            name: '8 events in the last 24 hours, at most 5 in one hour',
        });
        expect(chart.tagName.toLowerCase()).toBe('svg');
        expect(chart.querySelectorAll('rect')).toHaveLength(3);
    });

    it('uses the singular for one event', () => {
        render(<Sparkline values={[0, 1]} />);

        expect(
            screen.getByRole('img', {
                name: '1 event in the last 24 hours, at most 1 in one hour',
            }),
        ).toBeInTheDocument();
    });

    it('shows a flat line when there is no data', () => {
        render(<Sparkline values={[]} />);

        const chart = screen.getByRole('img', {
            name: 'No events in the last 24 hours',
        });
        expect(chart.querySelectorAll('rect')).toHaveLength(0);
        expect(chart.querySelectorAll('line')).toHaveLength(1);
    });

    it('takes extra classes, so a page can hide it on small screens', () => {
        render(<Sparkline values={[1]} className="hidden md:block" />);

        expect(screen.getByRole('img')).toHaveClass('hidden', 'md:block');
    });

    it('shows a flat line when every hour is zero', () => {
        render(<Sparkline values={Array.from({ length: 24 }, () => 0)} />);

        const chart = screen.getByRole('img', {
            name: 'No events in the last 24 hours',
        });
        expect(chart.querySelectorAll('rect')).toHaveLength(0);
    });
});

describe('TagSummary', () => {
    const issuesPath = '/projects/7/issues';
    const tags: TagSummaryData[] = [
        {
            key: 'browser',
            total: 1200,
            values: [
                { value: 'Chrome', count: 900, share: 0.75 },
                { value: 'Firefox', count: 4, share: 0.004 },
            ],
        },
    ];

    it('links a tag value to the issue list filtered by key:value', () => {
        render(<TagSummary tags={tags} issuesPath={issuesPath} />);

        expect(screen.getByRole('link', { name: 'Chrome' })).toHaveAttribute(
            'href',
            '/projects/7/issues?tag[]=browser:Chrome',
        );
    });

    it('keeps the current filters and goes back to page 1', () => {
        const filters = {
            ...withIssueFilters(DEFAULT_ISSUE_FILTERS, {
                status: 'resolved',
                tags: [{ key: 'os', value: 'Linux' }],
            }),
            page: 3,
        };

        render(
            <TagSummary
                tags={tags}
                issuesPath={issuesPath}
                filters={filters}
            />,
        );

        expect(screen.getByRole('link', { name: 'Firefox' })).toHaveAttribute(
            'href',
            '/projects/7/issues?status=resolved&tag[]=os:Linux&tag[]=browser:Firefox',
        );
    });

    it('gives a tag value link a 40 px target on a touch screen', () => {
        render(<TagSummary tags={tags} issuesPath={issuesPath} />);

        expect(screen.getByRole('link', { name: 'Chrome' })).toHaveClass(
            'py-1',
            'pointer-coarse:py-3',
        );
    });

    it('shows 8 tags, and the others on request', () => {
        const many = Array.from({ length: 60 }, (_, index) => ({
            key: `tag-${index}`,
            total: 1,
            values: [{ value: `value-${index}`, count: 1, share: 1 }],
        }));
        render(<TagSummary tags={many} issuesPath={issuesPath} />);

        expect(screen.getAllByRole('heading', { level: 3 })).toHaveLength(8);
        const button = screen.getByRole('button', {
            name: 'Show all 60 tags',
        });
        fireEvent.click(button);
        expect(screen.getAllByRole('heading', { level: 3 })).toHaveLength(60);
        expect(button).toHaveAccessibleName('Show 8 tags');
    });

    it('says how many more tags the events have', () => {
        const { rerender } = render(
            <TagSummary tags={tags} issuesPath={issuesPath} />,
        );
        expect(screen.queryByText(/more tags?/)).not.toBeInTheDocument();

        rerender(
            <TagSummary tags={tags} omitted={1200} issuesPath={issuesPath} />,
        );
        expect(
            screen.getByText(
                'The events have 1,200 more tags. The page does not show them.',
            ),
        ).toBeInTheDocument();

        rerender(
            <TagSummary tags={tags} omitted={1} issuesPath={issuesPath} />,
        );
        expect(
            screen.getByText(
                'The events have 1 more tag. The page does not show it.',
            ),
        ).toBeInTheDocument();
    });

    it('shows 7 characters of a commit and keeps the full value in the link', () => {
        const sha = '9f2c1ab47de05b3c8a61f0d2e7b94c5a13d8e6f0';
        render(
            <TagSummary
                tags={[
                    {
                        key: 'release',
                        total: 1,
                        values: [{ value: sha, count: 1, share: 1 }],
                    },
                ]}
                issuesPath={issuesPath}
            />,
        );

        const link = screen.getByRole('link', { name: '9f2c1ab' });
        expect(link).toHaveAttribute(
            'title',
            `Show the issues with release: ${sha}`,
        );
        expect(link).toHaveAttribute(
            'href',
            `/projects/7/issues?tag[]=release:${sha}`,
        );
    });

    it('names the limit only when the counts can leave out events', () => {
        const summary = (events: number, omitted = 0) => (
            <TagSummary
                tags={tags}
                omitted={omitted}
                issuesPath={issuesPath}
                events={events}
            />
        );
        const text = 'Newest events, at most 5,000';
        const { rerender } = render(summary(5000));
        expect(screen.queryByText(text)).not.toBeInTheDocument();

        rerender(summary(5001));
        expect(screen.getByText(text)).toBeInTheDocument();

        // The server also stops after 50,000 tags. An event has each key one
        // time at most, so 500 events with 100 keys cannot have more.
        const more = 100 - tags.length;
        rerender(summary(500, more));
        expect(screen.queryByText(text)).not.toBeInTheDocument();

        rerender(summary(501, more));
        expect(screen.getByText(text)).toBeInTheDocument();
    });

    it('shows no copy button on a tag value', () => {
        render(<TagSummary tags={tags} issuesPath={issuesPath} />);

        expect(screen.queryByRole('button')).not.toBeInTheDocument();
    });

    it('shows a value as text when its key contains a colon', () => {
        render(
            <TagSummary
                tags={[
                    {
                        key: 'a:b',
                        total: 1,
                        values: [{ value: 'c', count: 1, share: 1 }],
                    },
                ]}
                issuesPath={issuesPath}
            />,
        );

        const value = screen.getByText('c');
        expect(value.closest('a')).toBeNull();
        expect(value).not.toHaveAttribute('aria-describedby');
        expect(screen.queryByText(/tags at most/)).not.toBeInTheDocument();
    });

    it('shows the count and the share of each value', () => {
        render(<TagSummary tags={tags} issuesPath={issuesPath} />);

        expect(screen.getByText('900 75%')).toBeInTheDocument();
        expect(screen.getByText('4 <1%')).toBeInTheDocument();
    });

    it('shortens a long value and shows the full value in a tooltip', () => {
        const value = 'a'.repeat(200);

        render(
            <TagSummary
                tags={[
                    {
                        key: 'url',
                        total: 1,
                        values: [{ value, count: 1, share: 1 }],
                    },
                ]}
                issuesPath={issuesPath}
            />,
        );

        const link = screen.getByRole('link', { name: value });
        expect(link).toHaveAttribute(
            'title',
            `Show the issues with url: ${value}`,
        );
        expect(link).toHaveClass('truncate');
    });

    it('renders tag keys and values as text', () => {
        render(
            <TagSummary
                tags={[
                    {
                        key: '<b>key</b>',
                        total: 1,
                        values: [
                            {
                                value: '<img src=x onerror=alert(1)>',
                                count: 1,
                                share: 1,
                            },
                        ],
                    },
                ]}
                issuesPath={issuesPath}
            />,
        );

        expect(screen.getByText('<b>key</b>')).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: '<img src=x onerror=alert(1)>' }),
        ).toBeInTheDocument();
        expect(document.querySelector('b, img')).toBeNull();
    });

    it('shows a value without a link when 3 tag filters exist', () => {
        const filters = withIssueFilters(DEFAULT_ISSUE_FILTERS, {
            tags: [
                { key: 'os', value: 'Linux' },
                { key: 'env', value: 'prod' },
                { key: 'browser', value: 'Chrome' },
            ],
        });

        render(
            <TagSummary
                tags={tags}
                issuesPath={issuesPath}
                filters={filters}
            />,
        );

        const firefox = screen.getByText('Firefox');
        expect(firefox.closest('a')).toBeNull();
        expect(firefox).toHaveAccessibleDescription(
            'You can filter by 3 tags at most. Remove a tag filter to add another.',
        );
        // A tag that is already a filter keeps its link.
        expect(
            screen.getByRole('link', { name: 'Chrome' }),
        ).toBeInTheDocument();
    });

    it('shows a short text when there are no tags', () => {
        render(<TagSummary tags={[]} issuesPath={issuesPath} />);

        expect(screen.getByText('No tags.')).toBeInTheDocument();
        expect(screen.queryByRole('link')).not.toBeInTheDocument();
    });
});
