import { render, screen } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';

import { NobodyBanner } from '@/components/alerts/NobodyBanner';
import { resetInertiaMock, setPageProps } from '@/test/inertia-mock';
import type { SilentAlerts } from '@/types/channels';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const ALL: SilentAlerts = {
    rules: ['New issues', 'Regressions'],
    every: true,
    has_channel: false,
    paused: [],
    no_email: [],
};
const SHOP = { id: 3, name: 'Shop' };

beforeEach(() => {
    resetInertiaMock();
    setPageProps({ workspace: { projects: [SHOP] } });
});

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
    render(<NobodyBanner project={SHOP} silent={silent} canManage />);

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
                project={SHOP}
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

it.each([
    [
        { paused: ['Team Slack'] },
        'Team Slack is paused. Turn it on in Channels, or add another channel.',
        'Team Slack is paused. Ask an admin to turn it on.',
    ],
    [
        { paused: ['Pager', 'Team Slack'], has_channel: true },
        'Pager and Team Slack are paused. Turn them on in Channels, or choose another channel.',
        'Pager and Team Slack are paused. Ask an admin to turn them on.',
    ],
    [
        { no_email: ['On call'] },
        'On call gets no alerts, because this server does not send email.',
        'On call gets no alerts, because this server does not send email. Ask an admin to add a channel.',
    ],
    [
        { paused: ['Team Slack'], no_email: ['A', 'B'], has_channel: true },
        'Team Slack is paused. Turn it on in Channels, or choose another channel. A and B get no alerts, because this server does not send email.',
        'Team Slack is paused. Ask an admin to turn it on. A and B get no alerts, because this server does not send email.',
    ],
])('names the channels that do not work: %o', (channels, admin, member) => {
    const banner = (canManage: boolean) => (
        <NobodyBanner
            project={SHOP}
            silent={{ ...ALL, ...channels }}
            canManage={canManage}
        />
    );
    const { rerender } = render(banner(true));
    const title = 'No one gets the alerts of Shop.';

    expect(screen.getByRole('status').textContent).toBe(title + admin);
    if ('paused' in channels) {
        expect(screen.getByRole('link', { name: 'Channels' })).toHaveAttribute(
            'href',
            '/channels',
        );
    }

    rerender(banner(false));
    expect(screen.getByRole('status').textContent).toBe(title + member);
    expect(screen.queryByRole('link')).toBeNull();
});

it('does not link to the channels of another organization', () => {
    setPageProps({ workspace: { projects: [] } });
    render(
        <NobodyBanner
            project={SHOP}
            silent={{ ...ALL, paused: ['Team Slack'] }}
            canManage
        />,
    );

    expect(
        screen.getByText('Team Slack is paused. Add another channel.'),
    ).toBeVisible();
    expect(screen.queryByRole('link')).toBeNull();
});
