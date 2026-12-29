import { fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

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
        regressed_at: null,
        regressed_in_release: null,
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
            screen
                .getByText('ConnectionException · ShippingRates::quote')
                .closest('[data-slot="issue-origin"]'),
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

    it('says in which release and when a regression came back, before the level', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[
                    row({
                        is_regression: true,
                        regressed_at: '2026-12-10T08:00:00Z',
                        regressed_in_release: '2026.12.1',
                    }),
                ]}
                filters={filters()}
            />,
        );

        const cells = screen.getAllByRole('row')[1];
        expect(cells).toHaveTextContent(
            /MOTH-7\s*Regression\s*in 2026\.12\.1\s*.+\s*Level error/,
        );
        expect(
            cells.querySelector('time[datetime="2026-12-10T08:00:00.000Z"]'),
        ).not.toBeNull();
        // The title and the last seen time only: j and Tab stay fast.
        expect(
            cells.querySelectorAll('a, button, [tabindex="0"]'),
        ).toHaveLength(2);
    });

    it('shows the full name of a release, and the short form of a commit', () => {
        const regression = (id: number, release: string) =>
            row({
                id,
                is_regression: true,
                regressed_at: '2026-12-10T08:00:00Z',
                regressed_in_release: release,
            });
        render(
            <IssueTable
                projectId={2}
                issues={[
                    regression(7, 'storefront@2026.12.1'),
                    regression(8, '9f2c41d7a86be03512cc7749e1f0ab6d5e8347c2'),
                ]}
                filters={filters()}
            />,
        );

        const name = screen.getByText('storefront@2026.12.1');
        expect(name.closest('.truncate')).toBeNull();
        expect(screen.getByText('9f2c41d')).toHaveAttribute(
            'title',
            '9f2c41d7a86be03512cc7749e1f0ab6d5e8347c2',
        );
    });

    it('says nothing of a release when the event of the regression had none', () => {
        render(
            <IssueTable
                projectId={2}
                issues={[
                    row({
                        is_regression: true,
                        regressed_at: '2026-12-10T08:00:00Z',
                    }),
                ]}
                filters={filters()}
            />,
        );

        expect(screen.getAllByRole('row')[1]).not.toHaveTextContent(/\bin /);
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

    describe('a click on the row', () => {
        const opened = vi.fn();

        // The row gives the click to the link. No page opens in a test.
        function onLink(event: MouseEvent): void {
            if ((event.target as Element).closest('a')) {
                event.preventDefault();
                opened({
                    href: (event.target as Element)
                        .closest('a')
                        ?.getAttribute('href'),
                    newTab: event.ctrlKey || event.metaKey,
                });
            }
        }

        function show() {
            document.addEventListener('click', onLink);
            render(
                <IssueTable
                    projectId={2}
                    issues={[
                        row(),
                        row({ id: 8, short_id: 'MOTH-8', title: 'Second' }),
                    ]}
                    filters={filters()}
                    selection={{
                        selected: new Set(),
                        onToggle: vi.fn(),
                        onToggleAll: vi.fn(),
                    }}
                />,
            );

            return screen.getAllByRole('row')[2];
        }

        afterEach(() => {
            document.removeEventListener('click', onLink);
            window.getSelection()?.removeAllRanges();
            opened.mockClear();
        });

        it('opens the issue one time from each part of the row', () => {
            const second = show();
            fireEvent.click(within(second).getByText('Nobody'));
            fireEvent.click(within(second).getByText('MOTH-8'));
            fireEvent.click(within(second).getByRole('link'));

            expect(opened.mock.calls).toEqual(
                Array.from({ length: 3 }, () => [
                    { href: '/projects/2/issues/8', newTab: false },
                ]),
            );
        });

        it('opens a new tab with the middle button and with Control', () => {
            const second = show();
            const cell = within(second).getByText('Nobody');
            fireEvent.click(cell, { ctrlKey: true });
            fireEvent(
                cell,
                new MouseEvent('auxclick', { bubbles: true, button: 1 }),
            );
            // The right button opens the menu of the browser.
            fireEvent(
                cell,
                new MouseEvent('auxclick', { bubbles: true, button: 2 }),
            );

            expect(opened.mock.calls).toEqual([
                [{ href: '/projects/2/issues/8', newTab: true }],
                [{ href: '/projects/2/issues/8', newTab: true }],
            ]);
        });

        it('leaves the checkbox and its cell alone', () => {
            const second = show();
            const checkbox = within(second).getByRole('checkbox');
            fireEvent.click(checkbox);
            fireEvent.click(checkbox.closest('label') as HTMLElement);

            expect(opened).not.toHaveBeenCalled();
        });

        it('does not open the issue while a person selects its text', () => {
            const second = show();
            window
                .getSelection()
                ?.selectAllChildren(within(second).getByRole('link'));
            fireEvent.click(within(second).getByText('MOTH-8'));

            expect(opened).not.toHaveBeenCalled();
        });

        it('selects no text with a press of Control, Meta or Shift, and opens the link', () => {
            const second = show();
            const cell = within(second).getByText('Nobody');

            for (const keys of [
                { ctrlKey: true },
                { metaKey: true },
                { shiftKey: true },
            ]) {
                // False: the row prevents the selection of the browser.
                expect(fireEvent.mouseDown(cell, keys)).toBe(false);
            }
            // A normal press can start a selection. The right button too.
            expect(fireEvent.mouseDown(cell)).toBe(true);
            expect(
                fireEvent.mouseDown(cell, { button: 2, ctrlKey: true }),
            ).toBe(true);
            // The link and the checkbox keep their own press.
            expect(
                fireEvent.mouseDown(within(second).getByRole('link'), {
                    ctrlKey: true,
                }),
            ).toBe(true);

            // Text that a person selected before does not stop the click.
            window
                .getSelection()
                ?.selectAllChildren(within(second).getByRole('link'));
            fireEvent.click(cell, { ctrlKey: true });
            expect(opened.mock.calls).toEqual([
                [{ href: '/projects/2/issues/8', newTab: true }],
            ]);
        });

        it('only closes a menu that is open', () => {
            const second = show();
            const cell = within(second).getByText('Nobody');
            const menu = document.createElement('div');
            menu.setAttribute('role', 'menu');
            document.body.append(menu);
            fireEvent.pointerDown(cell);
            menu.remove();
            fireEvent.click(cell);
            expect(opened).not.toHaveBeenCalled();

            fireEvent.pointerDown(cell);
            fireEvent.click(cell);
            expect(opened).toHaveBeenCalledTimes(1);
        });
    });
});
