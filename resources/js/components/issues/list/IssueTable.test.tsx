import { fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { describe, expect, it, vi } from 'vitest';

import {
    IssueListEmpty,
    IssueTable,
} from '@/components/issues/list/IssueTable';
import type { IssueFilters } from '@/lib/issue-filters';
import { DEFAULT_ISSUE_FILTERS } from '@/lib/issue-filters';
import type { IssueRow } from '@/types/issues';

vi.mock('@inertiajs/react', () => ({
    Link: ({
        href,
        children,
        ...rest
    }: Omit<ComponentProps<'a'>, 'href'> & {
        href: string | { url: string };
    }) => (
        <a href={typeof href === 'string' ? href : href.url} {...rest}>
            {children}
        </a>
    ),
}));

const longTitle =
    'Illuminate\\Http\\Client\\ConnectionException: cURL error 28: Operation timed out after 10001 milliseconds';

function row(overrides: Partial<IssueRow> = {}): IssueRow {
    return {
        id: 7,
        title: longTitle,
        culprit: 'App\\Services\\ShippingRates::quote',
        level: 'error',
        status: 'unresolved',
        is_regression: false,
        times_seen: 1240,
        users_seen: 86,
        first_seen: '2026-12-01T10:00:00Z',
        last_seen: '2026-12-12T09:30:00Z',
        assignee: null,
        sparkline: Array.from({ length: 24 }, () => 0),
        ...overrides,
    };
}

function filters(changes: Partial<IssueFilters> = {}): IssueFilters {
    return { ...DEFAULT_ISSUE_FILTERS, ...changes };
}

const counts = { unresolved: 0, resolved: 0, muted: 0 };

describe('IssueTable', () => {
    it('names the table by the status and the sort, and marks the sorted column', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[row()]}
                filters={filters({ status: 'muted', sort: 'users' })}
            />,
        );

        const table = screen.getByRole('table', {
            name: 'Muted issues, sorted by users',
        });
        expect(
            within(table).getByRole('columnheader', { name: 'Users' }),
        ).toHaveAttribute('aria-sort', 'descending');
        expect(
            within(table).getByRole('columnheader', { name: 'Last seen' }),
        ).not.toHaveAttribute('aria-sort');
    });

    it('shows the title as text with the full title in a tooltip and links the issue', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[row({ title: '<b>not bold</b>' })]}
                filters={filters()}
            />,
        );

        const link = screen.getByRole('link', { name: '<b>not bold</b>' });
        expect(link).toHaveAttribute('title', '<b>not bold</b>');
        expect(link).toHaveAttribute('href', '/projects/2/issues/7');
        expect(link.querySelector('b')).toBeNull();
    });

    it('breaks a long class name after a namespace separator, not inside a word', () => {
        render(
            <IssueTable projectId={2} issues={[row()]} filters={filters()} />,
        );

        const link = screen.getByRole('link', { name: longTitle });
        expect(link.textContent).toBe(longTitle);
        // One break point after each of the 3 backslashes.
        expect(link.querySelectorAll('wbr')).toHaveLength(3);
        expect(link.querySelector('wbr')?.previousSibling?.textContent).toBe(
            'Illuminate\\',
        );
    });

    it('shows the level, "Nobody", the counts and the last seen time', () => {
        render(
            <IssueTable projectId={2} issues={[row()]} filters={filters()} />,
        );

        const cells = screen.getAllByRole('row')[1];
        expect(within(cells).getByText('error')).toBeInTheDocument();
        expect(within(cells).getByText('Nobody')).toBeInTheDocument();
        expect(within(cells).getAllByText(/1,240/).length).toBeGreaterThan(0);
        expect(
            cells.querySelector('time[datetime="2026-12-12T09:30:00.000Z"]'),
        ).not.toBeNull();
    });

    it('shows the regression mark on an unresolved issue', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[row({ is_regression: true })]}
                filters={filters()}
            />,
        );

        expect(screen.getByText('Regression')).toBeInTheDocument();
    });

    it('shows the status of each issue on the All tab', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[row({ status: 'resolved' })]}
                filters={filters({ status: 'all' })}
            />,
        );

        expect(screen.getByText('Resolved')).toBeInTheDocument();
    });
});

describe('IssueListEmpty', () => {
    it('offers to clear the filters when a filter is on', () => {
        const onClearFilters = vi.fn();
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ query: 'nothing' })}
                counts={counts}
                onClearFilters={onClearFilters}
            />,
        );

        expect(
            screen.getByText('No issue matches these filters.'),
        ).toBeInTheDocument();
        fireEvent.click(
            screen.getByRole('button', { name: 'Clear the filters' }),
        );
        expect(onClearFilters).toHaveBeenCalledOnce();
    });

    it('says "No unresolved issues." when every issue is resolved or muted', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters()}
                counts={{ ...counts, resolved: 3 }}
                onClearFilters={vi.fn()}
            />,
        );

        expect(screen.getByText('No unresolved issues.')).toBeInTheDocument();
        expect(screen.queryByText('No errors yet.')).toBeNull();
    });

    it('links the setup guide when the project has no issue', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ status: 'all' })}
                counts={counts}
                onClearFilters={vi.fn()}
            />,
        );

        expect(screen.getByText('No errors yet.')).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Open the setup guide' }),
        ).toHaveAttribute('href', '/projects/2/first-event');
    });

    it('names the status, with no setup guide, when the counts did not load', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters()}
                counts={undefined}
                onClearFilters={vi.fn()}
            />,
        );

        expect(screen.getByText('No unresolved issues.')).toBeInTheDocument();
        expect(screen.queryByText('No errors yet.')).toBeNull();
        expect(screen.queryByText(/Each issue of this project/)).toBeNull();
    });

    it('names the status of an empty tab', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ status: 'muted' })}
                counts={{ ...counts, unresolved: 4 }}
                onClearFilters={vi.fn()}
            />,
        );

        expect(screen.getByText('No muted issues.')).toBeInTheDocument();
    });

    it('links the first page when a later page has no issue', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ status: 'resolved', page: 3 })}
                counts={{ ...counts, resolved: 4 }}
                onClearFilters={vi.fn()}
            />,
        );

        expect(
            screen.getByText('This page has no issues.'),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Go to the first page' }),
        ).toHaveAttribute('href', '/projects/2/issues?status=resolved');
    });
});
