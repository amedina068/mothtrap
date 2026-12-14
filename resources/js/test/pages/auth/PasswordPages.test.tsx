import { render, screen } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import ConfirmPassword from '@/pages/auth/ConfirmPassword';
import ForgotPassword from '@/pages/auth/ForgotPassword';
import Login from '@/pages/auth/Login';
import ResetPassword from '@/pages/auth/ResetPassword';
import VerifyEmail from '@/pages/auth/VerifyEmail';

type FormState = { errors: Record<string, string>; processing: boolean };

let formState: FormState;

vi.mock('@inertiajs/react', () => ({
    Head: () => null,
    Link: ({
        href,
        children,
        as,
        method,
        ...rest
    }: Omit<ComponentProps<'a'>, 'href'> & {
        href: string | { url: string; method?: string };
        as?: string;
        method?: string;
    }) => {
        const url = typeof href === 'string' ? href : href.url;
        const verb = method ?? (typeof href === 'string' ? 'get' : href.method);

        return as === 'button' ? (
            <button type="button" data-href={url} data-method={verb}>
                {children}
            </button>
        ) : (
            <a href={url} {...rest}>
                {children}
            </a>
        );
    },
    Form: ({
        action,
        method,
        children,
    }: {
        action: string;
        method: string;
        children: ReactNode | ((state: FormState) => ReactNode);
    }) => (
        <form action={action} method={method}>
            {typeof children === 'function' ? children(formState) : children}
        </form>
    ),
}));

beforeAll(() => {
    // The Radix checkbox of the login page measures itself. jsdom has no
    // ResizeObserver.
    globalThis.ResizeObserver ??= class {
        observe() {}
        unobserve() {}
        disconnect() {}
    };
});

beforeEach(() => {
    formState = { errors: {}, processing: false };
});

function submitButton(name: string): HTMLElement {
    return screen.getByRole('button', { name });
}

describe('ForgotPassword', () => {
    it('asks for the email address and links back to the login page', () => {
        render(<ForgotPassword />);

        expect(
            screen.getByRole('heading', { level: 1, name: 'Forgot password' }),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('Email address')).toBeRequired();
        expect(
            submitButton('Send the reset link').closest('form'),
        ).toHaveAttribute('action', '/forgot-password');
        expect(screen.getByRole('link', { name: 'log in' })).toHaveAttribute(
            'href',
            '/login',
        );
        expect(screen.getByRole('status')).toBeEmptyDOMElement();
    });

    it('shows the status of the server in a live region', () => {
        render(
            <ForgotPassword status="We have emailed your password reset link." />,
        );

        expect(screen.getByRole('status')).toHaveTextContent(
            'We have emailed your password reset link.',
        );
    });

    it('announces the throttle error and keeps the busy button focusable', () => {
        formState = {
            errors: { email: 'Please wait before retrying.' },
            processing: true,
        };
        render(<ForgotPassword />);

        expect(screen.getByRole('alert')).toHaveTextContent(
            'Please wait before retrying.',
        );
        expect(screen.getByLabelText('Email address')).toHaveFocus();
        expect(submitButton('Send the reset link')).toHaveAttribute(
            'aria-disabled',
            'true',
        );
    });
});

describe('ResetPassword', () => {
    it('sends the token with the read-only email address and two passwords', () => {
        render(
            <ResetPassword
                token="token-example"
                email="rae@example.com"
                passwordRules="minlength: 8;"
            />,
        );

        const form = submitButton('Reset the password').closest('form')!;
        expect(form).toHaveAttribute('action', '/reset-password');
        expect(form.querySelector('input[name="token"]')).toHaveValue(
            'token-example',
        );
        expect(screen.getByLabelText('Email address')).toHaveValue(
            'rae@example.com',
        );
        expect(screen.getByLabelText('Email address')).toHaveAttribute(
            'readonly',
        );
        expect(screen.getByLabelText('Password')).toHaveAttribute(
            'passwordrules',
            'minlength: 8;',
        );
        expect(screen.getByLabelText('Confirm password')).toBeRequired();
    });

    it('puts a token error on the email field and moves the focus there', () => {
        formState.errors = { email: 'This password reset token is invalid.' };
        render(
            <ResetPassword
                token="old"
                email="rae@example.com"
                passwordRules=""
            />,
        );

        const email = screen.getByLabelText('Email address');
        expect(email).toHaveAccessibleDescription(
            'This password reset token is invalid.',
        );
        expect(email).toHaveFocus();
    });
});

describe('VerifyEmail', () => {
    it('offers a new link and the log out', () => {
        render(<VerifyEmail />);

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'Verify your email address',
            }),
        ).toBeInTheDocument();
        expect(
            submitButton('Resend the verification email').closest('form'),
        ).toHaveAttribute('action', '/email/verification-notification');
        expect(screen.getByRole('button', { name: 'Log out' })).toHaveAttribute(
            'data-method',
            'post',
        );
    });

    it('says that a new link was sent, and shows any other status as is', () => {
        const { rerender } = render(
            <VerifyEmail status="verification-link-sent" />,
        );
        expect(screen.getByRole('status')).toHaveTextContent(
            'We sent a new verification link to your email address.',
        );

        rerender(<VerifyEmail status="Your session ended. Log in again." />);
        expect(screen.getByRole('status')).toHaveTextContent(
            'Your session ended. Log in again.',
        );
    });
});

describe('ConfirmPassword', () => {
    it('uses the app voice and the rustybar brand', () => {
        render(<ConfirmPassword />);

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'Confirm your password',
            }),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'rustybar' }),
        ).toBeInTheDocument();
        expect(document.body).not.toHaveTextContent(
            /secure area of the application/i,
        );
        // After a POST, Laravel sends the user back to the last page, and
        // the action did not run (T-083a).
        expect(
            screen.getByText(/If you clicked a button there, click it again\./),
        ).toBeInTheDocument();
        expect(
            submitButton('Confirm the password').closest('form'),
        ).toHaveAttribute('action', '/user/confirm-password');
    });

    it('announces a wrong password and moves the focus to the field', () => {
        formState.errors = { password: 'The provided password was incorrect.' };
        render(<ConfirmPassword />);

        expect(screen.getByRole('alert')).toHaveTextContent(
            'The provided password was incorrect.',
        );
        expect(screen.getByLabelText('Password')).toHaveFocus();
    });
});

describe('Login', () => {
    it('announces the lockout on the email field and keeps the busy button focusable', () => {
        const lockout =
            'Too many login attempts. Please try again in 42 seconds.';
        formState = { errors: { email: lockout }, processing: true };
        render(
            <Login
                canResetPassword
                status="Your session ended. Log in again."
            />,
        );

        expect(screen.getByRole('status')).toHaveTextContent(
            'Your session ended. Log in again.',
        );
        expect(screen.getByRole('alert')).toHaveTextContent(lockout);
        expect(screen.getByLabelText('Email address')).toHaveFocus();

        const button = submitButton('Log in');
        expect(button).not.toBeDisabled();
        expect(button).toHaveAttribute('aria-disabled', 'true');
        expect(button).toHaveAttribute('aria-busy', 'true');
    });
});
