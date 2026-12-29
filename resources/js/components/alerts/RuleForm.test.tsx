import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import { RuleForm } from '@/components/alerts/RuleForm';
import { useBackCloses } from '@/hooks/use-back-closes';
import type { AlertChannel, AlertRule } from '@/types/alerts';

type Sent = { url: string; method: string; data: Record<string, unknown> };

type SubmitOptions = {
    onSuccess?: () => void;
    onHttpException?: (response: { status: number }) => boolean;
};

// The requests that the form sent, the errors and the processing state of
// the next render, and the HTTP status of the next response.
const inertia = vi.hoisted(() => ({
    sent: [] as Sent[],
    errors: {} as Record<string, string>,
    processing: false,
    status: 302,
    mailHealth: null as string | null,
}));

// use-back-closes.test.ts tests the history. Here it is a spy.
vi.mock('@/hooks/use-back-closes', () => ({ useBackCloses: vi.fn() }));

vi.mock('@inertiajs/react', async () => {
    const { useState } = await import('react');

    return {
        usePage: () => ({ props: { mail_health: inertia.mailHealth } }),
        Link: ({ children, href }: { children: ReactNode; href: unknown }) => (
            <a href={String((href as { url: string }).url)}>{children}</a>
        ),
        useForm: <T extends Record<string, unknown>>(initial: T) => {
            const [data, setState] = useState(initial);

            return {
                data,
                errors: inertia.errors,
                processing: inertia.processing,
                setData: (key: keyof T, value: unknown) =>
                    setState((current) => ({ ...current, [key]: value })),
                submit: (
                    route: { url: string; method: string },
                    options: SubmitOptions,
                ) => {
                    inertia.sent.push({ ...route, data });

                    if (inertia.status >= 500) {
                        options.onHttpException?.({ status: inertia.status });
                    } else {
                        options.onSuccess?.();
                    }
                },
            };
        },
    };
});

const channels: AlertChannel[] = [
    {
        id: 1,
        name: 'On-call email',
        type: 'email',
        is_active: true,
        last_error: null,
        last_error_at: null,
    },
    {
        id: 2,
        name: 'Incident bot',
        type: 'webhook',
        is_active: false,
        last_error: null,
        last_error_at: null,
    },
];

const rule: AlertRule = {
    id: 7,
    name: 'Old staging',
    trigger: 'new_issue',
    threshold_count: null,
    threshold_window_minutes: null,
    environment: 'staging',
    min_level: 'error',
    cooldown_minutes: 60,
    is_active: false,
    last_fired_at: null,
    channel_ids: [2],
};

function renderForm(
    props: Partial<Parameters<typeof RuleForm>[0]> = {},
): ReturnType<typeof vi.fn> {
    const onOpenChange = vi.fn();
    render(
        <RuleForm
            open
            onOpenChange={onOpenChange}
            project={{ id: 3, name: 'Storefront' }}
            rule={null}
            channels={channels}
            environments={['production']}
            levels={['warning', 'error', 'fatal']}
            triggers={['new_issue', 'regression', 'threshold']}
            {...props}
        />,
    );

    return onOpenChange;
}

function save(): void {
    fireEvent.click(screen.getByRole('button', { name: 'Save the rule' }));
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
    inertia.sent = [];
    inertia.errors = {};
    inertia.processing = false;
    inertia.status = 302;
    inertia.mailHealth = null;
});

describe('RuleForm', () => {
    it('creates a threshold rule with the active channels', () => {
        const onOpenChange = renderForm();

        expect(screen.getByLabelText(/On-call email/)).toBeChecked();
        expect(screen.getByLabelText(/Incident bot/)).not.toBeChecked();
        expect(screen.queryByLabelText('Events')).not.toBeInTheDocument();

        fireEvent.change(screen.getByLabelText('Name'), {
            target: { value: 'Spikes' },
        });
        fireEvent.change(screen.getByLabelText('Send when'), {
            target: { value: 'threshold' },
        });
        fireEvent.change(screen.getByLabelText('Events'), {
            target: { value: '10' },
        });
        fireEvent.change(screen.getByLabelText('In minutes'), {
            target: { value: '5' },
        });
        save();

        expect(inertia.sent).toEqual([
            {
                url: '/projects/3/alerts',
                method: 'post',
                data: expect.objectContaining({
                    name: 'Spikes',
                    trigger: 'threshold',
                    threshold_count: '10',
                    threshold_window_minutes: '5',
                    environment: '',
                    channel_ids: [1],
                    is_active: true,
                }),
            },
        ]);
        expect(onOpenChange).toHaveBeenCalledWith(false);
    });

    it('keeps the hidden environment of a rule, so a save does not change the scope', () => {
        renderForm({ rule });

        const environment = screen.getByLabelText('Environment');
        expect(environment).toHaveValue('staging');
        expect(environment).toHaveAccessibleDescription(
            'This environment is hidden. The rule still uses it.',
        );

        save();

        expect(inertia.sent[0]).toMatchObject({
            url: '/projects/3/alerts/7',
            method: 'patch',
            data: {
                environment: 'staging',
                min_level: 'error',
                is_active: false,
                channel_ids: [2],
            },
        });
    });

    it('says that the list does not have all the environments', () => {
        renderForm({ omittedEnvironments: 1200 });
        expect(
            screen.getByLabelText('Environment'),
        ).toHaveAccessibleDescription(
            'The project has 1,200 more environments. The list does not show them.',
        );
        cleanup();

        // The environment of the rule can be one of the others.
        renderForm({ rule, omittedEnvironments: 1 });
        expect(
            screen.getByLabelText('Environment'),
        ).toHaveAccessibleDescription(
            'This environment is hidden or is not in the list. The rule still uses it.',
        );
    });

    it('links each server error to its input', () => {
        inertia.errors = {
            name: 'The name field is required.',
            'channel_ids.0': 'The selected channel is invalid.',
        };
        renderForm();

        expect(screen.getByLabelText('Name')).toHaveAccessibleDescription(
            'The name field is required.',
        );
        expect(
            screen.getByRole('group', { name: 'Channels' }),
        ).toHaveAccessibleDescription('The selected channel is invalid.');
    });

    it('says which channel does not work next to its checkbox', () => {
        inertia.mailHealth = 'This server sends no email.';
        renderForm({
            channels: [
                ...channels,
                {
                    ...channels[1],
                    id: 3,
                    name: '#errors',
                    type: 'slack',
                    is_active: true,
                    last_error: 'Slack returned HTTP 404.',
                },
            ],
        });

        expect(
            screen.getByRole('checkbox', {
                name: '#errors Slack (last send failed)',
            }),
        ).toBeEnabled();
        expect(
            screen.getByRole('checkbox', {
                name: 'On-call email Email (email is not set up)',
            }),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('checkbox', {
                name: 'Incident bot Webhook (paused)',
            }),
        ).toBeInTheDocument();
    });

    it('links to the channels page when the organization has no channel', () => {
        renderForm({ channels: [] });

        expect(
            screen.getByRole('link', { name: 'Add a channel' }),
        ).toHaveAttribute('href', '/channels');
    });

    it('closes on Back while it is open', () => {
        const onOpenChange = renderForm();
        const [open, onBack] = vi.mocked(useBackCloses).mock.lastCall ?? [];

        expect(open).toBe(true);
        onBack?.();
        expect(onOpenChange).toHaveBeenCalledWith(false);
    });

    it('disables Save the rule and marks it busy while the save runs', () => {
        inertia.processing = true;
        renderForm();

        const button = screen.getByRole('button', { name: 'Save the rule' });
        expect(button).toHaveAttribute('aria-disabled', 'true');
        expect(button).toHaveAttribute('aria-busy', 'true');

        // A second click while the save runs sends nothing.
        fireEvent.click(button);
        expect(inertia.sent).toHaveLength(0);
    });

    it('shows a server error with Try again and stays open', () => {
        inertia.status = 500;
        const onOpenChange = renderForm();
        fireEvent.change(screen.getByLabelText('Name'), {
            target: { value: 'Spikes' },
        });
        save();

        const banner = screen.getByRole('alert');
        expect(banner).toHaveTextContent('The rule was not saved.');
        expect(banner).toHaveTextContent(
            'The server had an error. Try again later.',
        );

        fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

        expect(inertia.sent).toHaveLength(2);
        expect(inertia.sent[1].data).toMatchObject({ name: 'Spikes' });
        expect(onOpenChange).not.toHaveBeenCalled();
        expect(screen.getByRole('dialog')).toBeInTheDocument();
    });
});

describe('the hints of the rule form', () => {
    it('says that the cooldown applies to each issue', () => {
        renderForm({ rule: { ...rule, trigger: 'threshold' } });

        expect(
            screen.getByText('at most one alert for each issue', {
                exact: false,
            }),
        ).toBeInTheDocument();
    });

    it.each([
        ['new_issue', 'when an issue gets worse and reaches this level'],
        ['regression', 'If the issue comes back below this level'],
        ['threshold', 'counts only the events of this level'],
    ] as const)('explains a minimum level for %s', (trigger, text) => {
        renderForm({
            rule: { ...rule, trigger, environment: null, min_level: 'error' },
        });

        expect(screen.getByText(text, { exact: false })).toBeInTheDocument();
        expect(
            screen.queryByText('from another environment', { exact: false }),
        ).not.toBeInTheDocument();
    });

    it.each([
        ['new_issue', 'the event that starts the issue or raises its level'],
        ['regression', 'the event that opens the issue again'],
        ['threshold', 'counts only the events of this environment'],
    ] as const)('explains an environment for %s', (trigger, text) => {
        renderForm({
            rule: { ...rule, trigger, environment: 'production' },
            environments: ['production'],
        });

        expect(screen.getByText(text, { exact: false })).toBeInTheDocument();
    });
});
