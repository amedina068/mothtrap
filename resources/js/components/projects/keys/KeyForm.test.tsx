import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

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
    kind: 'rustybar',
    public_key: `mts_${'•'.repeat(28)}cdef`,
    masked: true,
    scope: 'server',
    is_active: true,
    rate_limit_per_minute: 120,
    last_used_at: null,
    created_at: '2026-12-11T10:00:00Z',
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
    masked: false,
    rate_limit_per_minute: null,
    allowed_origins: ['https://shop.example.com'],
};

function renderForm(
    projectKey: ProjectKey,
    projectRateLimit: number | null = null,
    defaultRateLimit: number | null = 1000,
) {
    const onOpenChange = vi.fn();
    const onFlash = vi.fn();

    render(
        <KeyForm
            open
            onOpenChange={onOpenChange}
            projectId={7}
            projectKey={projectKey}
            projectRateLimit={projectRateLimit}
            defaultRateLimit={defaultRateLimit}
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

    it('edits the name and the limit of a key, never the value', () => {
        renderForm(key);

        expect(
            screen.getByRole('dialog', { name: 'Edit the key Default' }),
        ).toBeInTheDocument();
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

    it.each<[number | null, number | null, string, string]>([
        [
            600,
            1000,
            '600 (project)',
            'The limit of the project also applies: 600 events each minute.',
        ],
        [
            null,
            1000,
            '1,000 (default)',
            'If it is empty, the default of the project applies: 1,000 events each minute. A limit here replaces the default.',
        ],
        [null, null, 'No limit', 'If it is empty, the key has no limit.'],
    ])(
        'says which limit applies with the project limit %s and the default %s',
        (projectLimit, defaultLimit, placeholder, hint) => {
            renderForm(browserKey, projectLimit, defaultLimit);

            const field = screen.getByLabelText(
                'Rate limit (events each minute)',
            );
            expect(field).toHaveAttribute('placeholder', placeholder);
            expect(field).toHaveAccessibleDescription(hint);
        },
    );

    it('edits the allowed origins of a browser key, one origin on each line', () => {
        renderForm(browserKey);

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
        renderForm(browserKey);

        fireEvent.change(screen.getByLabelText('Allowed origins'), {
            target: { value: '  ' },
        });
        submit('Save the key');

        expect(inertia.sent[0]?.data.allowed_origins).toEqual([]);
    });

    it('shows the allowed origins field only for a browser key', () => {
        renderForm(key);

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

        renderForm(browserKey);

        const field = screen.getByLabelText('Allowed origins');
        expect(field).toHaveAttribute('aria-invalid', 'true');
        expect(field).toHaveAccessibleDescription(
            expect.stringContaining('The origin example.com is not valid.'),
        );
    });

    it('shows the field errors of the server on their inputs', () => {
        inertia.errors = {
            name: 'The name field is required.',
        };

        renderForm(key);

        expect(screen.getByLabelText('Name')).toHaveAttribute(
            'aria-invalid',
            'true',
        );
        expect(screen.getByLabelText('Name')).toHaveAccessibleDescription(
            'The name field is required.',
        );
    });

    it('disables the buttons while the request runs', () => {
        inertia.processing = true;

        renderForm(key);

        expect(screen.getByRole('button', { name: 'Cancel' })).toBeDisabled();
        expect(
            screen.getByRole('button', { name: 'Save the key' }),
        ).toHaveAttribute('aria-busy', 'true');
    });
});
