import { render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';

import { NobodyBanner } from '@/components/alerts/NobodyBanner';
import type { SilentAlerts } from '@/types/channels';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const ALL: SilentAlerts = {
    rules: ['New issues', 'Regressions'],
    every: true,
    has_channel: false,
};

it.each([
    [ALL, 'No one gets the alerts of Shop.'],
    [
        { ...ALL, every: false, rules: ['New issues'] },
        'No one gets the alerts of the rule New issues in Shop.',
    ],
    [
        { ...ALL, every: false },
        'No one gets the alerts of the rules New issues and Regressions in Shop.',
    ],
    [
        { ...ALL, every: false, rules: ['A', 'B', 'C', 'D', 'E'] },
        'No one gets the alerts of the rules A, B, C, and 2 more in Shop.',
    ],
])('names the rules when some of them work', (silent, text) => {
    render(<NobodyBanner projectName="Shop" silent={silent} canManage />);

    expect(screen.getByRole('status')).toHaveTextContent(text);
    expect(screen.queryByRole('link')).toBeNull();
});

it.each([
    [false, 'Add a channel', 'Ask an admin to add a channel.'],
    [
        true,
        'Choose a channel',
        'Ask an admin to choose a channel in the alert rules of this project.',
    ],
])(
    'links an admin to the alert rules and sends a member to an admin',
    (has_channel, link, text) => {
        const banner = (canManage: boolean) => (
            <NobodyBanner
                projectName="Shop"
                silent={{ ...ALL, has_channel }}
                canManage={canManage}
                href={{ url: '/projects/3/alerts' }}
            />
        );
        const { rerender } = render(banner(true));

        expect(screen.getByRole('link', { name: link })).toHaveAttribute(
            'href',
            '/projects/3/alerts',
        );

        rerender(banner(false));
        expect(screen.queryByRole('link')).toBeNull();
        expect(screen.getByText(text)).toBeVisible();
    },
);
