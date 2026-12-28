import { render, screen, within } from '@testing-library/react';
import { beforeAll, describe, expect, it, vi } from 'vitest';

import { EventNav } from '@/components/issues/detail/EventNav';
import type { EventSummary } from '@/types/issues';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

beforeAll(() => {
    vi.stubEnv('TZ', 'America/Mexico_City');
});

function nav(
    event_id: string,
    occurred_at: string | null,
    received_at = '2026-12-25T09:15:00Z',
) {
    return (
        <EventNav
            projectId={2}
            issueId={7}
            event={{ event_id, occurred_at, received_at } as EventSummary}
            navigation={{ older: 'x', newer: null, oldest: 'y', latest: 'z' }}
        />
    );
}

describe('EventNav', () => {
    it('shows and announces the exact time of each event of a burst', () => {
        const { rerender } = render(nav('a', '2026-12-25T09:14:46Z'));

        const position = within(screen.getByRole('navigation')).getByText(
            '2026-12-25 03:14:46',
        ).parentElement as HTMLElement;
        expect(position).toHaveTextContent('Event 2026-12-25 03:14:46');
        expect(position).toHaveAttribute('aria-live', 'polite');
        expect(position).toHaveAttribute('aria-atomic', 'true');

        // The live region stays, and its text changes.
        rerender(nav('b', '2026-12-25T09:14:41Z'));
        expect(position).toHaveTextContent('Event 2026-12-25 03:14:41');

        // Two events of one second: a new element, so a screen reader speaks.
        const time = position.querySelector('time');
        rerender(nav('c', '2026-12-25T09:14:41Z'));
        expect(position.querySelector('time')).not.toBe(time);
    });

    it('shows when the event arrived if it has no time of its own', () => {
        render(nav('a', null));

        expect(screen.getByText('2026-12-25 03:15:00')).toBeVisible();
    });

    it('keeps the older and the newer event on a phone', () => {
        render(nav('a', null));

        for (const name of ['Oldest event', 'Latest event']) {
            expect(screen.getByLabelText(name)).toHaveClass('max-sm:hidden');
        }
        for (const name of ['Older event', 'Newer event']) {
            expect(screen.getByLabelText(name)).not.toHaveClass(
                'max-sm:hidden',
            );
        }
    });
});
