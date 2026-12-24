import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { IssueFacts } from '@/components/issues/detail/IssueFacts';
import type { IssueSummary } from '@/types/issues';

const issue = {
    id: 48213,
    project_id: 7,
    first_seen: '2026-12-01T10:00:00Z',
    last_seen: '2026-12-12T09:30:00Z',
    times_seen: 3000,
    times_sampled: 2900,
    users_seen: 3,
    first_release: null,
    last_release: null,
} as IssueSummary;

const live = { status: 'live', resume: vi.fn() } as never;

describe('IssueFacts', () => {
    it('says that the issue is sampled, and how many events', () => {
        render(<IssueFacts issue={issue} counts={issue} live={live} />);

        expect(screen.getByText(/This issue is sampled/)).toHaveTextContent(
            '2,900 of 3,000 events came over the limit for each issue.',
        );
        expect(screen.getByText(/This issue is sampled/)).toHaveTextContent(
            'Users and Tags do not include them.',
        );
        expect(screen.getByText('at least 3')).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Open the project settings' }),
        ).toHaveAttribute('href', '/projects/7/settings');
    });

    it('does not talk about samples when each event is stored', () => {
        const counts = { ...issue, times_sampled: 0 };
        render(<IssueFacts issue={counts} counts={counts} live={live} />);

        expect(
            screen.queryByText(/This issue is sampled/),
        ).not.toBeInTheDocument();
        expect(screen.queryByText(/at least/)).not.toBeInTheDocument();
    });
});
