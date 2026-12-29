import {
    act,
    cleanup,
    fireEvent,
    render,
    screen,
    within,
} from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Show from '@/pages/issues/Show';
import { resetInertiaMock } from '@/test/inertia-mock';
import type {
    ExceptionValue,
    Frame,
    IssueDetail,
    TicketProviders,
} from '@/types/issues';

/** True while the server sends the deferred props. */
let loading = false;

vi.mock('@inertiajs/react', async () => ({
    ...(await import('@/test/inertia-mock')),
    Deferred: ({
        children,
        fallback,
    }: {
        children: () => ReactNode;
        fallback: ReactNode;
    }) => (loading ? fallback : children()),
}));

vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

vi.mock('@/hooks/use-live-poll', () => ({
    useLivePoll: () => ({ status: 'live', resume: vi.fn() }),
}));

const SHA = '9f2c1ab47de05b3c8a61f0d2e7b94c5a13d8e6f0';

const appFrame: Frame = {
    filename: 'app/Services/Payments.php',
    abs_path: null,
    module: null,
    function: 'App\\Services\\Payments::charge',
    lineno: 44,
    colno: null,
    in_app: true,
    pre_context: [],
    context_line: 'throw new PaymentDeclined();',
    post_context: [],
    vars: null,
    source_url: null,
    source_ref: null,
};

const exception: ExceptionValue = {
    type: 'App\\Exceptions\\PaymentDeclined',
    value: 'The bank declined the card.',
    module: null,
    mechanism: { handled: false },
    frames: [appFrame],
};

function detail(overrides: Partial<IssueDetail> = {}): IssueDetail {
    return {
        issue: {
            id: 7,
            short_id: 'MOTH-7',
            project_id: 2,
            title: 'App\\Exceptions\\PaymentDeclined: The bank declined the card.',
            culprit: 'App\\Services\\Payments::charge',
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
            first_release: SHA,
            last_release: SHA,
            assignee: null,
        },
        event: {
            id: 9,
            event_id: 'c0ffee00-0000-4000-8000-000000000001',
            received_at: '2026-12-12T09:30:00Z',
            occurred_at: '2026-12-12T09:29:58Z',
            environment: 'production',
            release: SHA,
            level: 'error',
            platform: 'php',
            user_id: '42',
            payload_size: 2048,
            message: null,
            message_template: null,
            transaction: 'POST /checkout/{order}',
            server_name: 'web-1',
            logger: null,
            dist: null,
            fingerprint: null,
            tags: {},
            extra: null,
            modules: null,
            sdk: { name: 'mothtrap.php.laravel', version: '0.3.0' },
            source: { protocol: 'rustybar', endpoint: 'batch' },
            client: { browser: null, os: null, device: null },
        },
        navigation: { older: null, newer: null, oldest: null, latest: null },
        exceptions: [exception],
        breadcrumbs: [],
        tags: [],
        user: { id: 42, email: 'ana@example.com', ip_address: '203.0.113.7' },
        request: {
            method: 'POST',
            url: 'https://shop.example.com/checkout/7?step=pay',
            query_string: null,
            query: [],
            headers: {},
            cookies: {},
            data: null,
            env: {},
        },
        contexts: {
            os: { name: 'Linux', version: '6.8' },
            runtime: { name: 'php', version: '8.4.28' },
            framework: {
                name: 'laravel',
                version: '13.17.0',
                route_uri: 'checkout/{order}',
                action: 'CheckoutController@store',
            },
            billing: { plan: 'pro' },
        },
        laravel: {
            kind: 'route',
            route: {
                method: 'POST',
                uri: '/checkout/{order}',
                action: 'CheckoutController@store',
                url: 'https://shop.example.com/checkout/7',
            },
            queue_job: null,
            command: null,
            versions: {
                laravel: '13.17.0',
                php: '8.4.28',
                sdk: 'mothtrap.php.laravel 0.3.0',
            },
        },
        ...overrides,
    };
}

const noProvider: TicketProviders = {
    providers: [],
    draft: { title: '', body: '' },
    can_connect: false,
};

function renderPage(
    data = detail(),
    props: Partial<Parameters<typeof Show>[0]> = {},
) {
    return render(
        <Show
            project={{ id: 2, name: 'Shop' }}
            detail={data}
            can={{ update: true, manage: false }}
            members={[]}
            activity={[]}
            tickets={[]}
            ticketProviders={noProvider}
            chart={{ hours: [], days: [] }}
            suspectCommits={null}
            {...props}
        />,
    );
}

function before(first: HTMLElement, second: HTMLElement): boolean {
    return Boolean(
        first.compareDocumentPosition(second) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    );
}

const region = (name: string | RegExp) => screen.getByRole('region', { name });

describe('issues/Show', () => {
    beforeEach(() => {
        resetInertiaMock();
        loading = false;
    });

    it('starts with the message, the class and the facts, then the stack trace', () => {
        renderPage();

        const title = screen.getByRole('heading', { level: 1 });
        expect(title).toHaveTextContent(/^The bank declined the card\.$/);
        const origin = screen.getByText('PaymentDeclined · Payments::charge');
        const facts = screen.getByRole('list', { name: 'Facts of the event' });
        const trace = region('Stack trace');
        const counts = screen.getByText('Events', { selector: 'dt' });
        const request = region('Request');

        expect(before(title, origin)).toBe(true);
        expect(before(origin, facts)).toBe(true);
        expect(before(facts, trace)).toBe(true);
        // The event is one block. The numbers of the issue come after it.
        expect(before(trace, request)).toBe(true);
        expect(before(request, region('Raw event'))).toBe(true);
        expect(before(region('Raw event'), counts)).toBe(true);
        expect(
            within(facts)
                .getAllByRole('listitem')
                .map((item) => item.textContent),
        ).toEqual([
            'User ana@example.com',
            'Environment production',
            'Release 9f2c1ab',
            'URL POST /checkout/7',
        ]);
        // The full class name stays in the stack trace.
        expect(
            within(trace).getByText('App\\Exceptions\\PaymentDeclined'),
        ).toBeInTheDocument();
        expect(within(trace).getByRole('figure')).toHaveTextContent(
            'Error line: throw new PaymentDeclined();',
        );
        // The message is in the title. The trace does not repeat it.
        expect(screen.getAllByText('The bank declined the card.')).toHaveLength(
            1,
        );
    });

    it('has the numbers at the top, for a screen reader at each width', () => {
        vi.useFakeTimers({ now: Date.parse('2026-12-03T10:00:00Z') });
        const data = detail();
        renderPage(data, {
            counts: { ...data.issue, times_seen: 1, times_sampled: 1 },
        });

        const line = screen.getByText(/^1 event · at least 3 users/);
        expect(line).toHaveTextContent(
            '1 event · at least 3 users · first seen 2d ago',
        );
        expect(line).not.toHaveAttribute('aria-hidden');
        expect(line).toHaveClass('xl:sr-only');
        // An element that a person cannot see takes no focus.
        expect(line.querySelector('[tabindex]')).toBeNull();
        vi.useRealTimers();
    });

    it('shows the URL and the job of an event that has both', () => {
        const job = (value: Record<string, unknown>) =>
            detail({ contexts: { job: value }, laravel: null });
        renderPage(job({ handler: 'ImportHandler', trigger: 'cron' }));
        const facts = () =>
            within(screen.getByRole('list', { name: 'Facts of the event' }))
                .getAllByRole('listitem')
                .map((item) => item.textContent)
                .slice(3);

        // A context of the app is not a queue job.
        expect(facts()).toEqual(['URL POST /checkout/7']);
        expect(screen.getByRole('heading', { name: 'job' })).toBeVisible();

        cleanup();
        renderPage(job({ name: 'App\\Jobs\\Import', queue: 'slow' }));
        expect(facts()).toEqual(['Job Import', 'URL POST /checkout/7']);

        cleanup();
        renderPage(job({ queue: 'slow' }));
        expect(facts()).toEqual(['URL POST /checkout/7']);
    });

    it('does not cut a message event that looks like a class', () => {
        const data = detail({ exceptions: [] });
        data.issue.title = 'App\\Orders\\Stuck';
        data.event!.message = 'App\\Orders\\Stuck';
        renderPage(data);

        expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(
            'App\\Orders\\Stuck',
        );
    });

    it('keeps the chart range and the suspect commits while the page loads again', () => {
        const chart = { hours: [], days: [] };
        const suspectCommits = {
            status: 'none' as const,
            message: 'No commit changed this file.',
            checked_at: null,
            commits: [],
            can_refresh: false,
        };
        const props = {
            project: { id: 2, name: 'Shop' },
            detail: detail(),
            can: { update: true, manage: false },
            members: [],
            activity: [],
            tickets: [],
            ticketProviders: noProvider,
        };
        const { rerender } = render(
            <Show {...props} chart={chart} suspectCommits={suspectCommits} />,
        );
        fireEvent.click(screen.getByRole('radio', { name: '14 days' }));

        // The answer to a POST does not have the deferred props.
        loading = true;
        rerender(<Show {...props} ticketProviders={undefined} />);
        expect(screen.getByRole('radio', { name: '14 days' })).toBeChecked();
        expect(screen.getByText(suspectCommits.message)).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Ticket' }),
        ).toBeInTheDocument();
    });

    it('says how many values of a very large event it does not show', () => {
        const data = detail();
        const { rerender } = renderPage(data);
        expect(screen.queryByRole('note')).not.toBeInTheDocument();

        const event = { ...data.event!, omitted_values: 390000 };
        rerender(
            <Show
                project={{ id: 2, name: 'Shop' }}
                detail={{ ...data, event }}
                can={{ update: true, manage: false }}
                members={[]}
                activity={[]}
                tickets={[]}
                ticketProviders={noProvider}
                chart={{ hours: [], days: [] }}
                suspectCommits={null}
            />,
        );

        expect(screen.getByRole('note')).toHaveTextContent(
            'The page does not show 390,000 of its values.',
        );
        // The server does not store all the values of a new event.
        expect(screen.getByRole('note')).not.toHaveTextContent('database');
    });

    it('says that a number is the ID of the user', () => {
        renderPage(detail({ user: { id: 44, ip_address: '203.0.113.7' } }));

        expect(
            within(
                screen.getByRole('list', { name: 'Facts of the event' }),
            ).getByText('ID 44'),
        ).toBeInTheDocument();
    });

    it('shows the browser and the system only when the server knows them', () => {
        const data = detail();
        const { rerender } = renderPage(data);
        expect(screen.queryByText(/Chrome 143/)).not.toBeInTheDocument();
        rerender(<div />);

        renderPage({
            ...data,
            event: {
                ...data.event!,
                client: { browser: 'Chrome 143', os: 'macOS', device: null },
            },
        });
        expect(screen.getByText('Chrome 143 · macOS')).toBeInTheDocument();
    });

    it('shows the value of the event when it differs from the title', () => {
        renderPage(
            detail({
                exceptions: [{ ...exception, value: 'The bank is closed.' }],
            }),
        );

        expect(
            within(region('Stack trace')).getByText('The bank is closed.'),
        ).toBeInTheDocument();
    });

    it('shortens a message of 10,000 characters and opens it on request', () => {
        const value = 'The row is not valid. '.repeat(460);
        const data = detail({ exceptions: [{ ...exception, value }] });
        data.issue.title = `ValueError: ${value.slice(0, 1000)}`;
        renderPage(data);

        const trace = region('Stack trace');
        const button = within(trace).getByRole('button', {
            name: 'Show the full message',
        });
        expect(button).toHaveAttribute('aria-expanded', 'false');
        fireEvent.click(button);
        expect(button).toHaveAttribute('aria-expanded', 'true');
        expect(button).toHaveAccessibleName('Show less of the message');
    });

    it('shows each fact of the event one time', () => {
        renderPage();

        const text = document.body.textContent;
        for (const value of [
            'CheckoutController@store',
            'checkout/{order}',
            '13.17.0',
            '8.4.28',
        ]) {
            expect(text.split(value), value).toHaveLength(2);
        }

        expect(
            within(region('Request'))
                .getAllByRole('term')
                .map((term) => term.textContent),
        ).toEqual(['Method', 'URL', 'Route', 'Action']);
        expect(
            screen.getByText('Linux 6.8 · PHP 8.4.28 · Laravel 13.17.0'),
        ).toBeInTheDocument();
        // An unknown context shows with its own name.
        expect(
            screen.getByRole('heading', { name: 'billing' }),
        ).toBeInTheDocument();
        expect(screen.getByText('IP address')).toBeInTheDocument();
        expect(
            within(region('Raw event'))
                .getAllByRole('term')
                .map((term) => term.textContent),
        ).toEqual([
            'Event ID',
            'Occurred at',
            'Received at',
            'Release',
            'Size',
            'Platform',
            'Server',
            'SDK',
            'Source',
        ]);
    });

    it('copies the event JSON with the protocol mothtrap', async () => {
        const writeText = vi.fn().mockResolvedValue(undefined);
        Object.defineProperty(navigator, 'clipboard', {
            value: { writeText },
            configurable: true,
        });
        renderPage();

        await act(async () => {
            fireEvent.click(
                screen.getByRole('button', { name: 'Copy the event JSON' }),
            );
        });

        const json = writeText.mock.calls[0][0] as string;
        expect(JSON.parse(json).event.source).toEqual({
            protocol: 'mothtrap',
            endpoint: 'batch',
        });
        expect(json).not.toContain('rustybar');
        Reflect.deleteProperty(navigator, 'clipboard');
    });

    it('lets a member link a ticket when no provider is connected', () => {
        renderPage();

        fireEvent.keyDown(screen.getByRole('button', { name: 'Ticket' }), {
            key: 'Enter',
        });

        expect(
            screen.getByRole('menuitem', { name: /^Link a ticket/ }),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('menuitem', { name: /^Connect/ }),
        ).not.toBeInTheDocument();
    });

    it('gives an admin a link to the integrations in the Ticket menu', () => {
        renderPage(detail(), {
            ticketProviders: { ...noProvider, can_connect: true },
        });

        const actions = screen.getByRole('group', { name: 'Issue actions' });
        fireEvent.keyDown(
            within(actions).getByRole('button', { name: 'Ticket' }),
            { key: 'Enter' },
        );

        expect(
            screen.getByRole('menuitem', {
                name: /^Connect GitHub or Linear/,
            }),
        ).toHaveAttribute('href', '/integrations');
        expect(
            screen.getByRole('menuitem', { name: /^Link a ticket/ }),
        ).toBeInTheDocument();
    });

    it('shows the event with no stack trace', () => {
        const data = detail({ exceptions: [] });
        data.issue.title = 'Disk is full';
        data.event!.message = 'Disk is full';
        renderPage(data);

        expect(
            screen.queryByRole('region', { name: 'Stack trace' }),
        ).not.toBeInTheDocument();
        expect(screen.getAllByText('Disk is full')).toHaveLength(1);
    });
});
