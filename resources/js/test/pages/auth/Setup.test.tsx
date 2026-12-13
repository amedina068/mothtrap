import { render, screen, within } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Setup from '@/pages/auth/Setup';

type FormState = { errors: Record<string, string>; processing: boolean };

let formState: FormState;

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    Link: ({
        href,
        children,
        ...rest
    }: Omit<ComponentProps<'a'>, 'href'> & {
        href: string | { url: string };
    }) => (
        <a href={typeof href === 'string' ? href : href.url} {...rest}>
            {children}
        </a>
    ),
    Form: ({
        action,
        method,
        children,
        className,
    }: {
        action: string;
        method: string;
        className?: string;
        children: ReactNode | ((state: FormState) => ReactNode);
    }) => (
        <form action={action} method={method} className={className}>
            {typeof children === 'function' ? children(formState) : children}
        </form>
    ),
}));

const commands = [
    { label: 'Docker', command: 'docker logs rustybar' },
    { label: 'Any install', command: 'php artisan rustybar:setup-url' },
];

function renderSetup(
    overrides: Partial<ComponentProps<typeof Setup>> = {},
): void {
    render(
        <Setup
            token=""
            tokenIsValid={false}
            tokenWasWrong={false}
            setupUrlCommands={commands}
            defaults={{ organization: 'My organization', project: 'My app' }}
            {...overrides}
        />,
    );
}

beforeEach(() => {
    formState = { errors: {}, processing: false };
});

describe('Setup without a valid token', () => {
    it('shows each command with a copy button that names it', () => {
        renderSetup();

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'Find the setup URL',
            }),
        ).toBeInTheDocument();

        for (const { label, command } of commands) {
            expect(screen.getByText(command)).toBeInTheDocument();
            expect(
                screen.getByRole('button', {
                    name: `Copy the ${label} command`,
                }),
            ).toBeInTheDocument();
        }
    });

    it('asks for the token in a field that the browser does not fill', () => {
        renderSetup();

        const field = screen.getByLabelText('Setup token or setup URL');
        expect(field).toHaveAttribute('autocomplete', 'off');
        expect(field).toHaveAttribute('name', 'token');
        expect(field.closest('form')).toHaveAttribute('method', 'get');
        expect(
            screen.getByRole('button', { name: 'Continue' }),
        ).toBeInTheDocument();
        expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    });

    it('says what to do after a wrong token', () => {
        renderSetup({ tokenWasWrong: true });

        expect(screen.getByRole('alert')).toHaveTextContent(
            /not correct.*Copy the full setup URL again/,
        );
    });
});

describe('Setup with a valid token', () => {
    const token = 'a-valid-setup-token';

    it('shows every field with a label and the defaults', () => {
        renderSetup({ token, tokenIsValid: true });

        expect(
            screen.getByRole('heading', { level: 1, name: 'Set up rustybar' }),
        ).toBeInTheDocument();

        for (const label of [
            'Name',
            'Email address',
            'Password',
            'Confirm password',
        ]) {
            expect(screen.getByLabelText(label)).toBeRequired();
        }

        expect(screen.getByLabelText('Organization')).toHaveValue(
            'My organization',
        );
        expect(screen.getByLabelText('First project')).toHaveValue('My app');
    });

    it('posts the token in the body, never in the URL', () => {
        renderSetup({ token, tokenIsValid: true });

        const form = screen
            .getByRole('button', { name: 'Create the instance' })
            .closest('form')!;
        expect(form).toHaveAttribute('method', 'post');
        expect(form).toHaveAttribute('action', '/setup');
        expect(form.querySelector('input[name="token"]')).toHaveValue(token);
    });

    it('connects each field error to its field', () => {
        formState.errors = {
            email: 'The email address is already taken.',
            password: 'The password confirmation does not match.',
        };
        renderSetup({ token, tokenIsValid: true });

        const email = screen.getByLabelText('Email address');
        expect(email).toHaveAttribute('aria-invalid', 'true');
        expect(email).toHaveAccessibleDescription(
            'The email address is already taken.',
        );
        expect(screen.getByLabelText('Password')).toHaveAccessibleDescription(
            'The password confirmation does not match.',
        );
        expect(screen.getByLabelText('Name')).not.toHaveAttribute(
            'aria-invalid',
        );
    });

    it('shows a token error as an alert', () => {
        formState.errors = { token: 'The setup token is not correct.' };
        renderSetup({ token, tokenIsValid: true });

        expect(
            within(screen.getByRole('alert')).getByText(
                'The setup token is not correct.',
            ),
        ).toBeInTheDocument();
    });

    it('disables the submit button with a spinner in flight', () => {
        formState.processing = true;
        renderSetup({ token, tokenIsValid: true });

        const button = screen.getByRole('button', {
            name: 'Create the instance',
        });
        expect(button).toBeDisabled();
        expect(button).toHaveAttribute('aria-busy', 'true');
    });
});
