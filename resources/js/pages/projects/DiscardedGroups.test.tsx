import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';

import DiscardedGroups from '@/pages/projects/DiscardedGroups';

const run = vi.hoisted(() => vi.fn());

vi.mock('@inertiajs/react', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@inertiajs/react')>()),
    Head: () => null,
    usePage: () => ({ url: '/projects/2/discarded-groups' }),
}));
vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
vi.mock('@/hooks/use-mutation', () => ({
    useMutation: () => ({ run, processing: () => false }),
}));

const group = {
    id: 4,
    title: 'KeyError: <b>refund</b>',
    culprit: null,
    level: 'error' as const,
    events: 1240,
    last_event_at: null,
    discarded_by: null,
    discarded_at: '2026-12-01T10:00:00Z',
};
const project = { id: 2, name: 'Shop' };

function show(data: (typeof group)[], manage: boolean): void {
    const meta = {
        from: 1,
        to: data.length,
        total: data.length,
        prev_cursor: null,
        next_cursor: null,
    };
    render(
        <DiscardedGroups
            project={project}
            groups={{ data, meta } as never}
            can={{ manage }}
        />,
    );
}

describe('DiscardedGroups', () => {
    it('shows the count and one button to stop the discard', () => {
        show([group], true);

        const row = screen.getByRole('listitem');
        expect(row).toHaveTextContent('KeyError: <b>refund</b>');
        expect(row).toHaveTextContent(
            '1,240 events discarded. Last one: none.',
        );
        expect(row).toHaveTextContent('Discarded by a removed user');

        fireEvent.click(
            screen.getByRole('button', {
                name: 'Stop the discard of KeyError: <b>refund</b>',
            }),
        );
        expect(run.mock.calls[0][1]).toMatchObject({
            url: '/projects/2/discarded-groups/4',
            method: 'delete',
        });
    });

    it('has no button for a member who cannot stop it', () => {
        show([group], false);

        expect(screen.queryByRole('button')).not.toBeInTheDocument();
        expect(
            screen.getByText('Only an admin or an owner can stop a discard.'),
        ).toBeInTheDocument();
    });

    it('says how to discard an error when the list is empty', () => {
        show([], true);

        expect(screen.getByText('No discarded errors.')).toBeInTheDocument();
    });
});
