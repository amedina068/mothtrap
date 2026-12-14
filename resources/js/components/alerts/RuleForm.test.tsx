import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import { RuleForm } from '@/components/alerts/RuleForm';
import type { AlertChannel, AlertRule } from '@/types/alerts';

type Sent = { url: string; method: string; data: Record<string, unknown> };

// The requests that the form sent, and the errors of the next render.
const inertia = vi.hoisted(() => ({
    sent: [] as Sent[],
    errors: {} as Record<string, string>,
}));

vi.mock('@inertiajs/react', async () => {
    const { useState } = await import('react');

    return {
        Link: ({ children, href }: { children: ReactNode; href: unknown }) => (
            <a href={String((href as { url: string }).url)}>{children}</a>
        ),
        useForm: <T extends Record<string, unknown>>(initial: T) => {
            const [data, setState] = useState(initial);

            return {
                data,
                errors: inertia.errors,
                processing: false,
                setData: (key: keyof T, value: unknown) =>
                    setState((current) => ({ ...current, [key]: value })),
                submit: (
                    route: { url: string; method: string },
                    options: { onSuccess?: () => void },
                ) => {
                    inertia.sent.push({ ...route, data });
                    options.onSuccess?.();
                },
            };
        },
    };
});

const channels: AlertChannel[] = [
    { id: 1, name: 'On-call email', type: 'email', is_active: true },
    { id: 2, name: 'Incident bot', type: 'webhook', is_active: false },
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

// jsdom has no scrollTo. The form restores the scroll after Back.
const scrollTo = vi.fn();

beforeAll(() => {
    window.scrollTo = scrollTo;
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

    it('links to the channels page when the organization has no channel', () => {
        renderForm({ channels: [] });

        expect(
            screen.getByRole('link', { name: 'Add a channel' }),
        ).toHaveAttribute('href', '/channels');
    });

    it('closes on Back and gives the entry its page state again', () => {
        const page = { page: { component: 'alerts/Index' } };
        window.history.replaceState(page, '');
        const before = window.history.length;

        const onOpenChange = renderForm();
        expect(window.history.length).toBe(before + 1);
        expect(window.history.state).toEqual(page);

        // Back lands on the entry with the null state.
        window.history.replaceState(null, '');
        window.dispatchEvent(new PopStateEvent('popstate', { state: null }));

        expect(onOpenChange).toHaveBeenCalledWith(false);
        expect(window.history.state).toEqual(page);
        expect(scrollTo).toHaveBeenCalledWith(0, 0);
    });
});
