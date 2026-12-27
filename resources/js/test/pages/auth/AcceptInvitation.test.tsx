import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import AcceptInvitation from '@/pages/auth/AcceptInvitation';
import { setFormState } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const invitation = {
    email: 'dev@example.com',
    role: 'admin',
    organization: 'Example Inc',
    expires_at: '2099-01-01T00:00:00Z',
};

beforeEach(() => {
    setFormState();
    window.history.replaceState(null, '', '/invitations/the-token');
});

describe('AcceptInvitation', () => {
    it('makes an account and posts to the URL of the link', () => {
        render(
            <AcceptInvitation
                invitation={invitation}
                mode="new"
                passwordRules="minlength: 12;"
                passwordHint="12 characters or more."
            />,
        );

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'Join an organization',
            }),
        ).toBeInTheDocument();
        expect(document.body).toHaveTextContent(
            'Join Example Inc as admin with dev@example.com.',
        );
        expect(screen.getByLabelText('Your name')).toBeRequired();
        const password = screen.getByLabelText('Password');
        expect(password).toBeRequired();
        expect(password).toHaveAttribute('passwordrules', 'minlength: 12;');
        expect(password).toHaveAccessibleDescription('12 characters or more.');
        // One field, because the person can read what they typed.
        expect(document.querySelectorAll('[type="password"]')).toHaveLength(1);
        fireEvent.click(
            screen.getByRole('button', { name: 'Show the password' }),
        );
        expect(password).toHaveAttribute('type', 'text');

        const form = screen
            .getByRole('button', { name: 'Make the account and join' })
            .closest('form');
        expect(form).toHaveAttribute('action', '/invitations/the-token');
        expect(form).toHaveAttribute('method', 'post');
    });

    it('shows a password error on its field and keeps the busy button', () => {
        setFormState({
            errors: {
                password: 'The password field must be at least 12 characters.',
            },
            processing: true,
        });
        render(<AcceptInvitation invitation={invitation} mode="new" />);

        expect(screen.getByLabelText('Password')).toHaveAttribute(
            'aria-invalid',
            'true',
        );
        expect(screen.getByRole('alert')).toHaveTextContent(
            'at least 12 characters',
        );
        expect(
            screen.getByRole('button', { name: 'Make the account and join' }),
        ).toHaveAttribute('aria-busy', 'true');
    });

    it('joins with one click for the invited user', () => {
        render(<AcceptInvitation invitation={invitation} mode="join" />);

        expect(screen.queryByLabelText('Your name')).not.toBeInTheDocument();
        expect(
            screen
                .getByRole('button', { name: 'Join Example Inc' })
                .closest('form'),
        ).toHaveAttribute('action', '/invitations/the-token');
    });

    it('announces a token error one time and shows it on the page', () => {
        const message =
            'This invitation is not valid. Ask an admin for a new link.';
        setFormState({ errors: { token: message } });
        render(<AcceptInvitation invitation={invitation} mode="join" />);

        // FormErrorAlert reads it. The visible copy is not a live region.
        expect(screen.getByRole('alert')).toHaveTextContent(message);
        expect(screen.getAllByRole('alert')).toHaveLength(1);
        expect(
            screen
                .getAllByText(message)
                .filter((node) => !node.closest('[role="alert"]')),
        ).toHaveLength(1);
    });

    it('asks an existing user to log in first', () => {
        render(<AcceptInvitation invitation={invitation} mode="login" />);

        expect(screen.getByRole('link', { name: 'Log in' })).toHaveAttribute(
            'href',
            '/login',
        );
        expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
    });

    it('asks another signed-in user to log out', () => {
        render(<AcceptInvitation invitation={invitation} mode="other" />);

        expect(
            screen.getByText(/You are logged in with another email address/),
        ).toBeInTheDocument();
        expect(screen.getByRole('button', { name: 'Log out' })).toHaveAttribute(
            'data-method',
            'post',
        );
    });

    it('says that a used or expired link does not work', () => {
        render(<AcceptInvitation invitation={null} />);

        expect(
            screen.getByText('This invitation link does not work.'),
        ).toBeInTheDocument();
        expect(screen.queryByRole('button')).not.toBeInTheDocument();
    });
});
