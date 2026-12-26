import { fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { IssueTable } from '@/components/issues/list/IssueTable';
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
        short_id: 'MOTH-7',
        title: longTitle,
        culprit: 'App\\Services\\ShippingRates::quote',
        level: 'error',
        status: 'unresolved',
        is_regression: false,
        resolved_in_release: null,
        resolved_in_next_release: false,
        muted_until: null,
        mute_condition: null,
        mute_count: null,
        times_seen: 1240,
        times_sampled: 0,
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

describe('IssueTable', () => {
    it('shows the short id in each row', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[row(), row({ id: 8, short_id: 'MOTH-8' })]}
                filters={filters()}
            />,
        );

        expect(screen.getByText('MOTH-7')).toBeInTheDocument();
        expect(screen.getByText('MOTH-8')).toBeInTheDocument();
    });

    it('shows the message first, then the class and the place', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[
                    row(),
                    row({ id: 8, title: 'App\\Exceptions\\Empty' }),
                ]}
                filters={filters()}
            />,
        );

        const link = screen.getByRole('link', {
            name: 'cURL error 28: Operation timed out after 10001 milliseconds',
        });
        expect(link).toHaveAttribute('title', longTitle);
        expect(
            screen.getByText('ConnectionException · ShippingRates::quote'),
        ).toHaveAttribute(
            'title',
            'Illuminate\\Http\\Client\\ConnectionException · App\\Services\\ShippingRates::quote',
        );
        // With no message, the short class name is line 1.
        expect(screen.getByRole('link', { name: 'Empty' })).toBeInTheDocument();
    });

    it('says that the users of a sampled issue are at least a number', () => {
        const { rerender } = render(
            <IssueTable
                projectId={2}
                issues={[row({ times_sampled: 900 })]}
                filters={filters()}
            />,
        );

        expect(screen.getByText('at least 86 users')).toBeInTheDocument();
        expect(
            screen.getByRole('cell', { name: 'at least 86' }),
        ).toBeInTheDocument();

        rerender(
            <IssueTable projectId={2} issues={[row()]} filters={filters()} />,
        );
        expect(screen.queryByText(/at least/)).not.toBeInTheDocument();
    });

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
        const message =
            'App\\Jobs\\SendInvoiceEmail has been attempted too many times.';
        render(
            <IssueTable
                projectId={2}
                issues={[row({ title: `LogicException: ${message}` })]}
                filters={filters()}
            />,
        );

        const link = screen.getByRole('link', { name: message });
        expect(link.textContent).toBe(message);
        expect(link.querySelector('wbr')).not.toBeNull();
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

    it('has no checkboxes without a selection', () => {
        render(
            <IssueTable projectId={2} issues={[row()]} filters={filters()} />,
        );

        expect(screen.queryByRole('checkbox')).toBeNull();
    });

    it('labels each checkbox, marks a selected row and selects all', () => {
        const onToggle = vi.fn();
        const onToggleAll = vi.fn();
        render(
            <IssueTable
                projectId={2}
                issues={[row(), row({ id: 8, title: 'Second' })]}
                filters={filters()}
                selection={{ selected: new Set([8]), onToggle, onToggleAll }}
            />,
        );

        const all = screen.getByRole('checkbox', {
            name: 'Select all issues on this page',
        });
        expect(all).toHaveAttribute('aria-checked', 'mixed');
        const second = screen.getByRole('checkbox', { name: 'Select Second' });
        expect(second).toBeChecked();
        expect(second.closest('tr')).toHaveAttribute('data-state', 'selected');

        fireEvent.click(all);
        expect(onToggleAll).toHaveBeenCalledWith(true);
        fireEvent.click(
            screen.getByRole('checkbox', { name: `Select ${longTitle}` }),
        );
        expect(onToggle).toHaveBeenCalledWith(7, true);
    });
});
