import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import ConfirmPassword from '@/pages/auth/ConfirmPassword';
import ForgotPassword from '@/pages/auth/ForgotPassword';
import Login from '@/pages/auth/Login';
import ResetPassword from '@/pages/auth/ResetPassword';
import VerifyEmail from '@/pages/auth/VerifyEmail';
import { setFormState } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

beforeEach(() => {
    setFormState();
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

    it('shows the command and no form when the server sends no mail', () => {
        const command =
            'docker exec mothtrap mothtrap user:password you@example.com';
        render(<ForgotPassword command={command} />);

        expect(
            screen.getByText(
                'This server cannot send email. Run this command on the server to get a reset link.',
            ),
        ).toBeVisible();
        expect(screen.getByText(command)).toBeVisible();
        expect(
            screen.getByRole('button', { name: 'Copy the command' }),
        ).toBeVisible();
        expect(screen.queryByLabelText('Email address')).toBeNull();
        expect(screen.getByRole('link', { name: 'log in' })).toBeVisible();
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
        setFormState({
            errors: { email: 'Please wait before retrying.' },
            processing: true,
        });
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
    it('sends the token with the read-only email address and one password', () => {
        render(
            <ResetPassword
                token="token-example"
                email="rae@example.com"
                passwordRules="minlength: 12;"
                passwordHint="12 characters or more."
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
        const password = screen.getByLabelText('New password');
        expect(password).toHaveAttribute('passwordrules', 'minlength: 12;');
        expect(password).toHaveAccessibleDescription('12 characters or more.');
        expect(form.querySelectorAll('[type="password"]')).toHaveLength(1);
        fireEvent.click(
            screen.getByRole('button', { name: 'Show the password' }),
        );
        expect(password).toHaveAttribute('type', 'text');
    });

    it('puts a token error on the email field and moves the focus there', () => {
        setFormState({
            errors: { email: 'This password reset token is invalid.' },
        });
        render(
            <ResetPassword
                token="old"
                email="rae@example.com"
                passwordRules=""
                passwordHint={null}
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
    it('uses the app voice and the Mothtrap brand', () => {
        render(<ConfirmPassword />);

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'Confirm your password',
            }),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Mothtrap' }),
        ).toBeInTheDocument();
        expect(document.body).not.toHaveTextContent(
            /secure area of the application/i,
        );
        expect(
            screen.getByText('Enter your password to continue.'),
        ).toBeInTheDocument();
        expect(
            submitButton('Confirm the password').closest('form'),
        ).toHaveAttribute('action', '/user/confirm-password');
    });

    it('tells to do the action again when a button sent the person here', () => {
        // After a POST, Laravel sends the user back to the last page, and
        // the action did not run (T-083a).
        render(<ConfirmPassword interrupted />);

        expect(
            screen.getByText(
                'Enter your password to continue. Then fill in the form or click the button again.',
            ),
        ).toBeInTheDocument();
    });

    it('announces a wrong password and moves the focus to the field', () => {
        setFormState({
            errors: { password: 'The provided password was incorrect.' },
        });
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
        setFormState({ errors: { email: lockout }, processing: true });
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
