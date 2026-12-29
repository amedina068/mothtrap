import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { IssueHeader } from '@/components/issues/detail/IssueHeader';
import type { IssueSummary } from '@/types/issues';

const issue: IssueSummary = {
    id: 48213,
    short_id: 'MOTH-48213',
    project_id: 2,
    title: 'RuntimeException: The invoice mailer failed',
    culprit: 'App\\Services\\InvoiceMailer::send',
    level: 'error',
    platform: 'php',
    status: 'unresolved',
    is_regression: false,
    regressed_at: null,
    regressed_in_release: null,
    resolved_at: null,
    resolved_in_release: null,
    resolved_in_next_release: false,
    muted_until: null,
    mute_condition: null,
    mute_count: null,
    mute_progress: null,
    mute_ended: null,
    first_seen: '2026-12-01T10:00:00Z',
    last_seen: '2026-12-12T09:30:00Z',
    times_seen: 12,
    times_sampled: 0,
    users_seen: 3,
    first_release: null,
    last_release: null,
    assignee: null,
};

describe('IssueHeader', () => {
    it('shows the short id with a copy button', async () => {
        const writeText = vi.fn().mockResolvedValue(undefined);
        Object.defineProperty(navigator, 'clipboard', {
            value: { writeText },
            configurable: true,
        });

        render(<IssueHeader issue={issue} link="https://errors.example/i" />);

        expect(screen.getByText('MOTH-48213')).toBeInTheDocument();
        fireEvent.click(
            screen.getByRole('button', { name: 'Copy the short id' }),
        );

        expect(writeText).toHaveBeenCalledWith('MOTH-48213');
        expect(await screen.findByText('Copied')).toBeInTheDocument();
    });

    it('shows the message first and the class second', () => {
        render(<IssueHeader issue={issue} link="https://errors.example/i" />);

        const title = screen.getByRole('heading', { level: 1 });
        expect(title).toHaveTextContent(/^The invoice mailer failed$/);
        // The full title stays in the tooltip.
        expect(title).toHaveAttribute('title', issue.title);
        expect(
            screen.getByText('RuntimeException · InvoiceMailer::send'),
        ).toHaveAttribute(
            'title',
            'RuntimeException · App\\Services\\InvoiceMailer::send',
        );
    });

    it('opens a long title on request', () => {
        render(
            <IssueHeader
                issue={{ ...issue, title: `Error: ${'long '.repeat(80)}` }}
                link="https://errors.example/i"
            />,
        );

        const title = screen.getByRole('heading', { level: 1 });
        const button = screen.getByRole('button', {
            name: 'Show the full title',
        });
        expect(title).toHaveClass('line-clamp-3');
        fireEvent.click(button);
        expect(title).not.toHaveClass('line-clamp-3');
        expect(button).toHaveAccessibleName('Show less of the title');
    });

    it('says what ends the mute', () => {
        const { rerender } = render(
            <IssueHeader
                issue={{
                    ...issue,
                    status: 'muted',
                    mute_condition: 'worse',
                    mute_count: 1200,
                }}
                link="https://errors.example/i"
            />,
        );
        expect(
            screen.getByText('until it gets worse: 1,200 events in one hour'),
        ).toBeInTheDocument();

        rerender(
            <IssueHeader
                issue={{
                    ...issue,
                    status: 'muted',
                    mute_condition: 'events',
                    mute_count: 100,
                    mute_progress: 2,
                }}
                link="https://errors.example/i"
            />,
        );
        expect(
            screen.getByText('until 100 more events (2 until now)'),
        ).toBeInTheDocument();

        rerender(
            <IssueHeader
                issue={{
                    ...issue,
                    status: 'muted',
                    mute_condition: 'events',
                    mute_count: 1,
                    mute_progress: 0,
                }}
                link="https://errors.example/i"
            />,
        );
        expect(
            screen.getByText('until 1 more event (0 until now)'),
        ).toBeInTheDocument();

        rerender(
            <IssueHeader
                issue={{ ...issue, status: 'muted' }}
                link="https://errors.example/i"
            />,
        );
        expect(screen.getByText('until you unmute it')).toBeInTheDocument();
    });

    it('says in which release and when a regression came back', () => {
        const regression = {
            ...issue,
            is_regression: true,
            regressed_at: '2026-12-10T08:00:00Z',
            regressed_in_release: '2026.12.1',
            last_release: '2026.12.9',
        };
        const { container, rerender } = render(
            <IssueHeader issue={regression} link="https://errors.example/i" />,
        );

        // Before the level, and not the last release.
        expect(container).toHaveTextContent(
            /MOTH-48213\s*Regression\s*in 2026\.12\.1\s*.+\s*Level error/,
        );
        expect(container).not.toHaveTextContent('2026.12.9');
        expect(
            container.querySelector(
                'time[datetime="2026-12-10T08:00:00.000Z"]',
            ),
        ).not.toBeNull();

        rerender(
            <IssueHeader
                issue={{ ...regression, status: 'resolved' }}
                link="https://errors.example/i"
            />,
        );
        expect(container).not.toHaveTextContent('Regression');
        expect(container.querySelector('time')).toBeNull();
    });

    it('shows the full name of the release, and a commit with a copy button', () => {
        const regression = (release: string) => (
            <IssueHeader
                issue={{
                    ...issue,
                    is_regression: true,
                    regressed_at: '2026-12-10T08:00:00Z',
                    regressed_in_release: release,
                }}
                link="https://errors.example/i"
            />
        );
        const { rerender } = render(regression('storefront@2026.12.1'));
        expect(
            screen.getByText('storefront@2026.12.1').closest('[class*=trunc]'),
        ).toBeNull();

        rerender(regression('9f2c41d7a86be03512cc7749e1f0ab6d5e8347c2'));
        expect(screen.getByText('9f2c41d')).toBeVisible();
        expect(
            screen.getByRole('button', { name: 'Copy the release' }),
        ).toBeVisible();
    });

    it('says why the issue came back', () => {
        render(
            <IssueHeader
                issue={{
                    ...issue,
                    mute_ended: {
                        condition: 'worse',
                        count: 480,
                        usual: 40,
                        muted_at: '2026-12-01T10:00:00Z',
                    },
                }}
                link="https://errors.example/i"
            />,
        );

        expect(screen.getByText(/^Muted on/)).toHaveTextContent(
            /^Muted on .+\. It came back because it is 12 times more frequent: 480 events in one hour\. Its busiest hour before the mute had 40\.$/,
        );
    });
});
