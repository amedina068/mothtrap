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
    {
        label: 'Docker or Docker Compose',
        command: 'docker exec mothtrap mothtrap setup-url',
    },
    { label: 'Without Docker', command: 'mothtrap setup-url' },
];

function renderSetup(
    overrides: Partial<ComponentProps<typeof Setup>> = {},
): void {
    render(
        <Setup
            tokenIsValid={false}
            tokenWasWrong={false}
            setupUrlCommands={commands}
            passwordRules="minlength: 12;"
            passwordHint="12 characters or more."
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
    it('asks for three values only', () => {
        renderSetup({ tokenIsValid: true });

        expect(
            screen.getByRole('heading', { level: 1, name: 'Set up Mothtrap' }),
        ).toBeInTheDocument();

        for (const label of ['Name', 'Email address', 'Password']) {
            expect(screen.getByLabelText(label)).toBeRequired();
        }

        expect(document.querySelectorAll('input')).toHaveLength(3);
        const password = screen.getByLabelText('Password');
        expect(password).toHaveAccessibleDescription('12 characters or more.');
        expect(password).toHaveAttribute('passwordrules', 'minlength: 12;');
    });

    it('posts to /setup with no token in the URL or the form', () => {
        renderSetup({ tokenIsValid: true });

        const form = screen
            .getByRole('button', { name: 'Create your account' })
            .closest('form')!;
        expect(form).toHaveAttribute('method', 'post');
        expect(form).toHaveAttribute('action', '/setup');
        expect(form.querySelector('input[name="token"]')).toBeNull();
    });

    it('gives each field its error through Field', () => {
        formState.errors = { email: 'The email address is already taken.' };
        renderSetup({ tokenIsValid: true });

        expect(
            screen.getByLabelText('Email address'),
        ).toHaveAccessibleDescription('The email address is already taken.');
    });

    it('shows a token error as an alert', () => {
        formState.errors = { token: 'The setup token is not correct.' };
        renderSetup({ tokenIsValid: true });

        expect(
            within(screen.getByRole('alert')).getByText(
                'The setup token is not correct.',
            ),
        ).toBeInTheDocument();
    });

    it('marks the submit button busy with a spinner in flight', () => {
        formState.processing = true;
        renderSetup({ tokenIsValid: true });

        const button = screen.getByRole('button', {
            name: 'Create your account',
        });
        expect(button).toHaveAttribute('aria-disabled', 'true');
        expect(button).toHaveAttribute('aria-busy', 'true');
    });
});
