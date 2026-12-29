import { fireEvent, render, screen } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { IssueListEmpty } from '@/components/issues/list/IssueListEmpty';
import type { IssueFilters } from '@/lib/issue-filters';
import { DEFAULT_ISSUE_FILTERS } from '@/lib/issue-filters';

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

function filters(changes: Partial<IssueFilters> = {}): IssueFilters {
    return { ...DEFAULT_ISSUE_FILTERS, ...changes };
}

const counts = { unresolved: 0, resolved: 0, muted: 0 };

describe('IssueListEmpty', () => {
    it('separates the thousands of the matches in other statuses', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ query: 'nothing' })}
                counts={counts}
                notes={{ elsewhere: 3120 }}
                onClearFilters={vi.fn()}
            />,
        );

        expect(
            screen.getByText('3,120 issues match in other statuses.'),
        ).toBeInTheDocument();
    });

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

    it.each<[string, Partial<IssueFilters>]>([
        ['is:resolved', { status: 'resolved', query: null }],
        ['timeout level:error', { level: 'error', query: 'timeout' }],
        [
            'tenant:acme',
            { tags: [{ key: 'tenant', value: 'acme' }], query: null },
        ],
    ])(
        'offers to filter by %s when a link searched for it as text',
        (query, changes) => {
            const onChange = vi.fn();
            render(
                <IssueListEmpty
                    projectId={2}
                    filters={filters({ query })}
                    counts={counts}
                    onClearFilters={vi.fn()}
                    onChange={onChange}
                />,
            );

            expect(
                screen.getByText(
                    `The search looked for the text "${query}" in the title and the culprit.`,
                ),
            ).toBeInTheDocument();
            fireEvent.click(
                screen.getByRole('button', { name: `Filter by ${query}` }),
            );
            expect(onChange).toHaveBeenCalledExactlyOnceWith(filters(changes));
        },
    );

    it.each([
        'timeout',
        'App\\Jobs\\Send::handle',
        'https://shop.example.com/pay',
        'ana@example.com',
        'is:broken',
    ])('offers no filter for the text %s', (query) => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ query })}
                counts={counts}
                onClearFilters={vi.fn()}
                onChange={vi.fn()}
            />,
        );

        expect(
            screen.getByText(
                'Change the search or the filters to see more issues.',
            ),
        ).toBeInTheDocument();
        expect(screen.queryByRole('button', { name: /^Filter by/ })).toBeNull();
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

    it('shows no setup guide when a person deleted all the issues', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ status: 'unresolved' })}
                counts={counts}
                hadIssue
                onClearFilters={vi.fn()}
            />,
        );

        expect(screen.getByText('No issues.')).toBeInTheDocument();
        expect(screen.queryByText('No errors yet.')).toBeNull();
        expect(screen.queryByRole('link')).toBeNull();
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

    it('removes one of several filters, and does not blame one of them', () => {
        const onChange = vi.fn();
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ level: 'debug', user: '42' })}
                counts={counts}
                onClearFilters={vi.fn()}
                onChange={onChange}
            />,
        );

        expect(
            screen.getByText('No issue matches all these filters.'),
        ).toBeInTheDocument();
        expect(screen.queryByText(/No error has/)).not.toBeInTheDocument();
        fireEvent.click(
            screen.getByRole('button', { name: 'Remove level: debug' }),
        );
        expect(onChange).toHaveBeenCalledWith(filters({ user: '42' }));
        expect(
            screen.getByRole('button', { name: 'Remove user: 42' }),
        ).toBeInTheDocument();
    });

    it('says that no error has the user only for that filter, with all errors in the search', () => {
        const { rerender } = render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ user: '42' })}
                counts={counts}
                onClearFilters={vi.fn()}
            />,
        );
        expect(
            screen.getByText(/No error has the user 42/),
        ).toBeInTheDocument();

        rerender(
            <IssueListEmpty
                projectId={2}
                filters={filters({ user: '42' })}
                counts={counts}
                notes={{ indexing: 40 }}
                onClearFilters={vi.fn()}
            />,
        );
        expect(screen.queryByText(/No error has/)).not.toBeInTheDocument();
    });

    it('links to the setup of the user when no error of the project has one', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ user: '42' })}
                counts={counts}
                notes={{ user_setup: 'https://docs.test/#identify-the-user' }}
                onClearFilters={vi.fn()}
            />,
        );

        expect(
            screen.getByText('No error of this project has a user.'),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'How to send the user' }),
        ).toHaveAttribute('href', 'https://docs.test/#identify-the-user');
    });
});
