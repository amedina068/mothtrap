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
    resolved_at: null,
    resolved_in_release: null,
    resolved_in_next_release: false,
    muted_until: null,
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
});
