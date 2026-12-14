import { act, fireEvent, render, screen, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/channels/Index';
import type { Channel, ChannelField } from '@/types/channels';

type SubmitOptions = {
    onFlash?: (flash: Record<string, unknown>) => void;
    onSuccess?: () => void;
};

type VisitOptions = { preserveState?: boolean; onFinish?: () => void };

// The flash of the next submit, the payloads that the form sent, the
// shared mail_health prop and the router visits.
const inertia = vi.hoisted(() => ({
    flash: {} as Record<string, unknown>,
    sent: [] as Record<string, unknown>[],
    mailHealth: null as string | null,
    visit: vi.fn<(route: { url: string }, options: VisitOptions) => void>(),
}));

vi.mock('@inertiajs/react', async () => {
    const { useRef, useState } = await import('react');

    return {
        Head: () => null,
        router: { visit: inertia.visit },
        usePage: () => ({ props: { mail_health: inertia.mailHealth } }),
        useForm: <T extends Record<string, unknown>>(initial: T) => {
            const [data, setState] = useState(initial);
            const transform = useRef((value: T): object => value);

            return {
                data,
                errors: {},
                processing: false,
                setData: (key: keyof T, value: unknown) =>
                    setState((current) => ({ ...current, [key]: value })),
                transform: (callback: (value: T) => object) => {
                    transform.current = callback;
                },
                submit: (_route: unknown, options: SubmitOptions) => {
                    inertia.sent.push(
                        transform.current(data) as Record<string, unknown>,
                    );
                    options.onFlash?.(inertia.flash);
                    options.onSuccess?.();
                },
            };
        },
    };
});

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
    inertia.flash = {};
    inertia.sent = [];
    inertia.mailHealth = null;
    inertia.visit.mockReset();
});

const email: Channel = {
    ...webhook,
    id: 8,
    type: 'email',
    name: 'On-call email',
    target: 'oncall@example.com',
    editable: { address: { value: 'oncall@example.com', set: true } },
};

const LOGGING =
    'Mail is set to log. Email alerts are written to the log, not sent. Set MAIL_MAILER to a mailer that sends email.';

describe('channels page', () => {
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
        inertia.flash = { channel_secret: 'whsec_example_value' };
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

        expect(inertia.sent).toEqual([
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
        inertia.mailHealth = LOGGING;
        renderPage([email]);

        const banner = screen.getByRole('status');
        expect(banner).toHaveTextContent('Email alerts stay on this server.');
        expect(banner).toHaveTextContent(LOGGING);
    });

    it('shows no mail banner without an email channel or when mail leaves the server', () => {
        inertia.mailHealth = LOGGING;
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

        inertia.mailHealth = null;
        renderPage([email]);
        expect(screen.queryByRole('status')).not.toBeInTheDocument();
    });

    it('sends a test and keeps the page state, busy until the visit ends', () => {
        renderPage([webhook, email]);

        const button = screen.getByRole('button', {
            name: 'Send a test to On-call email',
        });
        fireEvent.click(button);

        expect(inertia.visit).toHaveBeenCalledTimes(1);
        const [route, options] = inertia.visit.mock.calls[0];
        expect(route.url).toBe('/channels/8/test');
        expect(options.preserveState).toBe(true);
        expect(button).toHaveAttribute('aria-busy', 'true');
        // The other channel can send its own test at the same time.
        expect(
            screen.getByRole('button', { name: 'Send a test to Incident bot' }),
        ).not.toHaveAttribute('aria-busy');

        // A second click while the test runs sends nothing.
        fireEvent.click(button);
        expect(inertia.visit).toHaveBeenCalledTimes(1);

        act(() => options.onFinish?.());
        expect(button).not.toHaveAttribute('aria-busy');
    });
});
