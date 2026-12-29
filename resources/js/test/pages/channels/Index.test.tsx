import {
    act,
    fireEvent,
    render,
    screen,
    waitFor,
    within,
} from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/channels/Index';
import {
    resetInertiaMock,
    router,
    setFlash,
    setPageProps,
    submitted,
    visits,
} from '@/test/inertia-mock';
import type { Channel, ChannelField } from '@/types/channels';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const fields: Record<string, ChannelField[]> = {
    email: [
        {
            name: 'address',
            label: 'Email address',
            input: 'email',
            secret: false,
            placeholder: null,
        },
    ],
    webhook: [
        {
            name: 'url',
            label: 'Webhook URL',
            input: 'url',
            secret: true,
            placeholder: null,
        },
    ],
};

const webhook: Channel = {
    id: 7,
    type: 'webhook',
    name: 'Incident bot',
    is_active: true,
    target: 'https://hooks.example.com/…',
    editable: {
        url: { value: null, set: true },
        secret: { value: null, set: true },
    },
    last_error: null,
    last_error_at: null,
    rules_count: 2,
    other_rules_count: 1,
};

function renderPage(channels: Channel[]): void {
    render(
        <Index
            channels={channels}
            types={['email', 'webhook']}
            fields={fields}
            can={{ manage: true }}
        />,
    );
}

beforeAll(() => {
    // The Radix dialog and checkbox measure their size. jsdom has no
    // ResizeObserver.
    globalThis.ResizeObserver ??= class {
        observe() {}
        unobserve() {}
        disconnect() {}
    };
});

beforeEach(() => {
    resetInertiaMock();
});

const email: Channel = {
    ...webhook,
    id: 8,
    type: 'email',
    name: 'On-call email',
    target: 'oncall@example.com',
    editable: { address: { value: 'oncall@example.com', set: true } },
};

const LOGGING = 'Email is not set up, so email alerts are not sent.';

describe('channels page', () => {
    it('offers the other rules only for an unused channel and a new one', () => {
        setFlash({ new_channel: 7 });
        renderPage([webhook, { ...email, rules_count: 0 }]);
        const name = 'Add to all alert rules for Incident bot';

        expect(screen.getByText('2 of 3 alert rules send here.')).toBeVisible();
        expect(screen.queryByRole('button', { name })).toBeNull();
        expect(
            screen.getByRole('button', {
                name: 'Add to all alert rules for On-call email',
            }),
        ).toBeVisible();

        // The flash of the create names the new channel.
        fireEvent.click(screen.getByRole('button', { name: 'Add a channel' }));
        fireEvent.click(
            screen.getByRole('button', { name: 'Add the channel' }),
        );
        fireEvent.click(screen.getByRole('button', { name }));

        expect(visits.map(({ url, method }) => [method, url])).toEqual([
            ['post', '/channels/7/rules'],
        ]);
    });

    it('moves the focus to the heading after the first channel is added', async () => {
        const page = (channels: Channel[]) => (
            <Index
                channels={channels}
                types={['email', 'webhook']}
                fields={fields}
                can={{ manage: true }}
            />
        );
        const { rerender } = render(page([]));

        const opener = screen.getByRole('button', { name: 'Add a channel' });
        opener.focus();
        fireEvent.click(opener);
        const add = screen.getByRole('button', { name: 'Add the channel' });
        // The server answers with the new list before the dialog closes.
        rerender(page([email]));
        fireEvent.click(add);

        await waitFor(() =>
            expect(
                screen.getByRole('heading', { level: 1, name: 'Channels' }),
            ).toHaveFocus(),
        );
    });

    it('shows the time and the text of the last failed send', () => {
        renderPage([
            {
                ...webhook,
                last_error: 'The webhook returned HTTP 500.',
                last_error_at: '2026-12-13T10:00:00Z',
            },
        ]);

        const item = screen.getByRole('listitem');
        expect(within(item).getByText(/The last send failed/)).toBeVisible();
        expect(item.querySelector('time')).toHaveAttribute(
            'datetime',
            '2026-12-13T10:00:00.000Z',
        );
        expect(
            within(item).getByText('The webhook returned HTTP 500.'),
        ).toBeVisible();
    });

    it('shows a new signing secret one time, and Done removes it', () => {
        setFlash({ channel_secret: 'whsec_example_value' });
        renderPage([webhook]);

        fireEvent.click(
            screen.getByRole('button', { name: 'Edit Incident bot' }),
        );
        fireEvent.click(
            screen.getByRole('button', { name: 'Save the channel' }),
        );

        expect(
            screen.getByText('Copy the signing secret now.'),
        ).toBeInTheDocument();
        expect(screen.getByText('whsec_example_value')).toBeInTheDocument();

        fireEvent.click(screen.getByRole('button', { name: 'Done' }));
        expect(
            screen.queryByText('Copy the signing secret now.'),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByText('whsec_example_value'),
        ).not.toBeInTheDocument();
    });

    it('sends only the inputs of fields(), with no secret key', () => {
        renderPage([webhook]);

        fireEvent.click(
            screen.getByRole('button', { name: 'Edit Incident bot' }),
        );
        fireEvent.click(
            screen.getByRole('button', { name: 'Save the channel' }),
        );

        expect(submitted).toEqual([
            {
                name: 'Incident bot',
                url: '',
                is_active: true,
                rotate_secret: false,
            },
        ]);
    });

    it('shows a new send failure as just now', () => {
        renderPage([
            {
                ...webhook,
                last_error: 'The webhook returned HTTP 500.',
                last_error_at: new Date().toISOString(),
            },
        ]);

        expect(
            within(screen.getByRole('listitem')).getByText('just now'),
        ).toBeVisible();
    });

    it('shows the mail banner as a status when an email channel stays on this server', () => {
        setPageProps({ mail_health: LOGGING });
        renderPage([email]);

        const banner = screen.getByRole('status');
        expect(banner).toHaveTextContent(LOGGING);
        expect(
            within(banner).getByRole('link', { name: 'Set up email' }),
        ).toHaveAttribute('href', expect.stringContaining('#set-up-email'));
    });

    it('starts with a type that works when the server sends no email', () => {
        setPageProps({ mail_health: LOGGING });
        renderPage([webhook]);
        fireEvent.click(screen.getByRole('button', { name: 'Add a channel' }));

        const type = screen.getByRole('combobox', { name: 'Type' });
        expect(type).toHaveValue('webhook');
        expect(type).not.toHaveAccessibleDescription();

        fireEvent.change(type, { target: { value: 'email' } });
        expect(type).toHaveAccessibleDescription(
            'This server does not send email. Set MAIL_MAILER to a mailer that sends email.',
        );
    });

    it('starts with email when the server sends email', () => {
        renderPage([webhook]);
        fireEvent.click(screen.getByRole('button', { name: 'Add a channel' }));

        const type = screen.getByRole('combobox', { name: 'Type' });
        expect(type).toHaveValue('email');
        expect(type).not.toHaveAccessibleDescription();
    });

    it('shows no mail banner without an email channel or when mail leaves the server', () => {
        setPageProps({ mail_health: LOGGING });
        const { unmount } = render(
            <Index
                channels={[webhook]}
                types={['email', 'webhook']}
                fields={fields}
                can={{ manage: true }}
            />,
        );
        expect(screen.queryByRole('status')).not.toBeInTheDocument();
        unmount();

        setPageProps({ mail_health: null });
        renderPage([email]);
        expect(screen.queryByRole('status')).not.toBeInTheDocument();
    });

    it('sends a test and keeps the page state, busy until the visit ends', () => {
        renderPage([webhook, email]);

        const button = screen.getByRole('button', {
            name: 'Send a test to On-call email',
        });
        fireEvent.click(button);

        expect(router.visit).toHaveBeenCalledTimes(1);
        const [route, options] = router.visit.mock.calls[0];
        expect(route.url).toBe('/channels/8/test');
        expect(options.preserveState).toBe(true);
        expect(button).toHaveAttribute('aria-busy', 'true');
        // The other channel can send its own test at the same time.
        expect(
            screen.getByRole('button', { name: 'Send a test to Incident bot' }),
        ).not.toHaveAttribute('aria-busy');

        // A second click while the test runs sends nothing.
        fireEvent.click(button);
        expect(router.visit).toHaveBeenCalledTimes(1);

        act(() => options.onFinish?.());
        expect(button).not.toHaveAttribute('aria-busy');
    });
});
