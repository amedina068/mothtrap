import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { KeyFormTarget } from '@/components/projects/keys/KeyForm';
import { KeyForm } from '@/components/projects/keys/KeyForm';
import type { ProjectKey } from '@/types/projects';

type Sent = { url: string; method: string; data: Record<string, unknown> };

type SubmitOptions = {
    onSuccess?: () => void;
    onFlash?: (flash: Record<string, unknown>) => void;
};

// The requests that the form sent, the errors and the processing state of
// the next render, and the flash of the next response.
const inertia = vi.hoisted(() => ({
    sent: [] as Sent[],
    errors: {} as Record<string, string>,
    processing: false,
    flash: {} as Record<string, unknown>,
}));

vi.mock('@inertiajs/react', async () => {
    const { useRef, useState } = await import('react');

    return {
        useForm: <T extends Record<string, unknown>>(initial: T) => {
            const [data, setState] = useState(initial);
            const transform = useRef(
                (value: T): Record<string, unknown> => value,
            );

            return {
                data,
                errors: inertia.errors,
                processing: inertia.processing,
                setData: (key: keyof T, value: unknown) =>
                    setState((current) => ({ ...current, [key]: value })),
                transform: (
                    callback: (value: T) => Record<string, unknown>,
                ) => {
                    transform.current = callback;
                },
                submit: (
                    route: { url: string; method: string },
                    options: SubmitOptions,
                ) => {
                    inertia.sent.push({
                        ...route,
                        data: transform.current(data),
                    });
                    options.onFlash?.(inertia.flash);
                    options.onSuccess?.();
                },
            };
        },
    };
});

const key: ProjectKey = {
    id: 3,
    name: 'Default',
    kind: 'sentry',
    public_key: 'f'.repeat(32),
    masked: false,
    scope: null,
    is_active: true,
    rate_limit_per_minute: 120,
    last_used_at: null,
    created_at: '2026-12-11T10:00:00Z',
    dsn: 'http://ffff@localhost/7',
    browser_used_at: null,
    allowed_origins: null,
};

const browserKey: ProjectKey = {
    ...key,
    id: 5,
    name: 'Browser key',
    kind: 'rustybar',
    public_key: `mtp_${'b'.repeat(32)}`,
    scope: 'browser',
    rate_limit_per_minute: null,
    dsn: null,
    allowed_origins: ['https://shop.example.com'],
};

const scopes = ['post_server_item', 'post_client_item'];

function renderForm(target: KeyFormTarget) {
    const onOpenChange = vi.fn();
    const onFlash = vi.fn();

    render(
        <KeyForm
            open
            onOpenChange={onOpenChange}
            projectId={7}
            target={target}
            scopes={scopes}
            onFlash={onFlash}
        />,
    );

    return { onOpenChange, onFlash };
}

function submit(label: string) {
    fireEvent.click(screen.getByRole('button', { name: label }));
}

describe('KeyForm', () => {
    beforeEach(() => {
        inertia.sent = [];
        inertia.errors = {};
        inertia.processing = false;
        inertia.flash = {};
    });

    it('creates a browser token by default and closes', () => {
        const { onOpenChange } = renderForm({
            mode: 'create',
            kind: 'rollbar',
        });

        expect(
            screen.getByRole('dialog', { name: 'Add a Rollbar token' }),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('Scope')).toHaveValue('post_client_item');

        submit('Create the key');

        expect(inertia.sent).toEqual([
            {
                url: '/projects/7/keys',
                method: 'post',
                data: {
                    name: 'Browser token',
                    kind: 'rollbar',
                    scope: 'post_client_item',
                    rate_limit_per_minute: null,
                },
            },
        ]);
        expect(onOpenChange).toHaveBeenCalledWith(false);
    });

    it('creates a DSN key with no scope and a number limit', () => {
        renderForm({ mode: 'create', kind: 'sentry' });

        expect(screen.queryByLabelText('Scope')).not.toBeInTheDocument();

        fireEvent.change(screen.getByLabelText('Name'), {
            target: { value: 'Worker DSN' },
        });
        fireEvent.change(
            screen.getByLabelText('Rate limit (events each minute)'),
            { target: { value: '250' } },
        );
        submit('Create the key');

        expect(inertia.sent[0]?.data).toEqual({
            name: 'Worker DSN',
            kind: 'sentry',
            scope: null,
            rate_limit_per_minute: 250,
        });
    });

    it('edits the name and the limit of a key, never the value', () => {
        renderForm({ mode: 'edit', key });

        expect(
            screen.getByRole('dialog', { name: 'Edit the key Default' }),
        ).toBeInTheDocument();
        expect(screen.queryByLabelText('Scope')).not.toBeInTheDocument();
        expect(
            screen.getByLabelText('Rate limit (events each minute)'),
        ).toHaveValue(120);

        fireEvent.change(screen.getByLabelText('Name'), {
            target: { value: 'Web app' },
        });
        fireEvent.change(
            screen.getByLabelText('Rate limit (events each minute)'),
            { target: { value: '' } },
        );
        submit('Save the key');

        expect(inertia.sent).toEqual([
            {
                url: '/projects/7/keys/3',
                method: 'patch',
                data: { name: 'Web app', rate_limit_per_minute: null },
            },
        ]);
    });

    it('edits the allowed origins of a browser key, one origin on each line', () => {
        renderForm({ mode: 'edit', key: browserKey });

        const field = screen.getByLabelText('Allowed origins');
        expect(field).toHaveValue('https://shop.example.com');
        expect(field).toHaveAccessibleDescription(
            expect.stringContaining('https://*.example.com'),
        );

        fireEvent.change(field, {
            target: {
                value: ' https://shop.example.com \n\nhttps://*.example.com, http://localhost:5173\n',
            },
        });
        submit('Save the key');

        expect(inertia.sent[0]?.data).toEqual({
            name: 'Browser key',
            rate_limit_per_minute: null,
            allowed_origins: [
                'https://shop.example.com',
                'https://*.example.com',
                'http://localhost:5173',
            ],
        });
    });

    it('sends an empty list when the allowed origins are empty', () => {
        renderForm({ mode: 'edit', key: browserKey });

        fireEvent.change(screen.getByLabelText('Allowed origins'), {
            target: { value: '  ' },
        });
        submit('Save the key');

        expect(inertia.sent[0]?.data.allowed_origins).toEqual([]);
    });

    it('shows the allowed origins field only for a browser key', () => {
        renderForm({ mode: 'edit', key });

        expect(
            screen.queryByLabelText('Allowed origins'),
        ).not.toBeInTheDocument();
        submit('Save the key');
        expect(inertia.sent[0]?.data).not.toHaveProperty('allowed_origins');
    });

    it('shows the error of the allowed origins on the field', () => {
        inertia.errors = {
            allowed_origins: 'The origin example.com is not valid.',
        };

        renderForm({ mode: 'edit', key: browserKey });

        const field = screen.getByLabelText('Allowed origins');
        expect(field).toHaveAttribute('aria-invalid', 'true');
        expect(field).toHaveAccessibleDescription(
            expect.stringContaining('The origin example.com is not valid.'),
        );
    });

    it('shows the field errors of the server on their inputs', () => {
        inertia.errors = {
            name: 'The name field is required.',
            scope: 'The scope field is required when kind is rollbar.',
        };

        renderForm({ mode: 'create', kind: 'rollbar' });

        expect(screen.getByLabelText('Name')).toHaveAttribute(
            'aria-invalid',
            'true',
        );
        expect(screen.getByLabelText('Name')).toHaveAccessibleDescription(
            'The name field is required.',
        );
        expect(screen.getByLabelText('Scope')).toHaveAttribute(
            'aria-invalid',
            'true',
        );
    });

    it('disables the buttons while the request runs', () => {
        inertia.processing = true;

        renderForm({ mode: 'edit', key });

        expect(screen.getByRole('button', { name: 'Cancel' })).toBeDisabled();
        expect(
            screen.getByRole('button', { name: 'Save the key' }),
        ).toHaveAttribute('aria-busy', 'true');
    });

    it('gives the flash of a new server token to the page', () => {
        inertia.flash = {
            server_token: { id: 9, name: 'Worker', value: 'a'.repeat(32) },
        };
        const { onFlash } = renderForm({ mode: 'create', kind: 'rollbar' });

        fireEvent.change(screen.getByLabelText('Scope'), {
            target: { value: 'post_server_item' },
        });
        submit('Create the key');

        expect(inertia.sent[0]?.data.scope).toBe('post_server_item');
        expect(onFlash).toHaveBeenCalledWith(inertia.flash);
    });
});
