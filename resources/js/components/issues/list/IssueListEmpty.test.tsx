import { fireEvent, render, screen } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { describe, expect, it, vi } from 'vitest';

import {
    IssueListEmpty,
    searchHint,
} from '@/components/issues/list/IssueListEmpty';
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

    it('explains that the search does not know filter words such as is:unresolved', () => {
        render(
            <IssueListEmpty
                projectId={2}
                filters={filters({ query: 'is:unresolved' })}
                counts={counts}
                onClearFilters={vi.fn()}
            />,
        );

        expect(
            screen.getByText(/The search reads only the title and the culprit/),
        ).toBeInTheDocument();
        expect(screen.getByText(/is:unresolved/)).toBeInTheDocument();
    });

    it('gives no search hint for plain words or a culprit with a colon in it', () => {
        expect(searchHint('timeout')).toBeNull();
        expect(searchHint('App\\Jobs\\Send::handle')).toBeNull();
        expect(searchHint(null)).toBeNull();
        expect(searchHint('https://shop.example.com/pay')).toBeNull();
        expect(searchHint('level:error')).not.toBeNull();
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
});
