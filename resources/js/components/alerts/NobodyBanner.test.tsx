import { render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';

import { NobodyBanner } from '@/components/alerts/NobodyBanner';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

it('names the project and links an admin to the channels', () => {
    render(<NobodyBanner projectName="Checkout" canManage />);

    expect(screen.getByRole('status')).toHaveTextContent(
        'No one gets the alerts of Checkout.',
    );
    expect(screen.getByRole('link', { name: 'Add a channel' })).toHaveAttribute(
        'href',
        '/channels',
    );
});

it('sends a member to an admin', () => {
    render(<NobodyBanner projectName="Checkout" canManage={false} />);

    expect(screen.queryByRole('link')).toBeNull();
    expect(screen.getByText('Ask an admin to add a channel.')).toBeVisible();
});
