import { act, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Profile from '@/pages/settings/Profile';
import {
    finishLastVisit,
    resetInertiaMock,
    setFormState,
    visits,
} from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/SettingsLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

function button(name: string): HTMLElement {
    return screen.getByRole('button', { name });
}

beforeEach(() => {
    resetInertiaMock();
});

describe('Profile', () => {
    it('has one h1 and the profile form with the shared user', () => {
        render(<Profile mustVerifyEmail={false} />);

        expect(
            screen.getByRole('heading', { level: 1, name: 'Profile settings' }),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('Name')).toHaveValue('Ana Example');
        expect(screen.getByLabelText('Email address')).toHaveValue(
            'ana@example.com',
        );
        const form = button('Save the profile').closest('form');
        expect(form?.action).toContain('/settings/profile?_method=PATCH');
        expect(
            screen.queryByText('Your email address is not verified.'),
        ).not.toBeInTheDocument();
    });

    it('asks for the password only after the email address changes', () => {
        render(<Profile mustVerifyEmail={false} />);
        expect(screen.queryByLabelText('Current password')).toBeNull();

        const email = screen.getByLabelText('Email address');
        fireEvent.change(email, { target: { value: 'new@example.com' } });
        expect(screen.getByLabelText('Current password')).toBeVisible();

        // The server stores the email in lowercase, so this is no change.
        fireEvent.change(email, { target: { value: 'ANA@example.com' } });
        expect(screen.queryByLabelText('Current password')).toBeNull();

        fireEvent.change(email, { target: { value: 'ana@example.com' } });
        expect(screen.queryByLabelText('Current password')).toBeNull();
    });

    it('shows a field error next to its field', () => {
        setFormState({
            errors: { email: 'The email has already been taken.' },
        });
        render(<Profile mustVerifyEmail={false} />);

        const field = screen.getByLabelText('Email address');
        expect(field).toHaveAttribute('aria-invalid', 'true');
        expect(field).toHaveAccessibleDescription(
            'The email has already been taken.',
        );
    });

    it('offers a new verification email when the email is not verified', () => {
        render(<Profile mustVerifyEmail status="verification-link-sent" />);

        expect(
            screen.getByText('Your email address is not verified.'),
        ).toBeInTheDocument();
        expect(button('Send the verification email again')).toHaveAttribute(
            'data-href',
            '/email/verification-notification',
        );
        expect(
            screen.getByText(/sent a new verification link/),
        ).toBeInTheDocument();
    });

    it('asks for the password before it deletes the account', () => {
        render(<Profile mustVerifyEmail={false} />);

        fireEvent.click(button('Delete my account'));
        const dialog = screen.getByRole('alertdialog', {
            name: 'Delete your account?',
        });
        expect(dialog).toBeInTheDocument();
        expect(button('Cancel')).toHaveFocus();

        const confirm = screen.getAllByRole('button', {
            name: 'Delete my account',
        });
        expect(confirm.at(-1)).toBeDisabled();

        fireEvent.change(screen.getByLabelText('Password'), {
            target: { value: 'secret' },
        });
        fireEvent.click(
            screen
                .getAllByRole('button', { name: 'Delete my account' })
                .at(-1)!,
        );

        expect(visits.at(-1)).toMatchObject({
            url: '/settings/profile',
            method: 'delete',
        });
        expect(visits.at(-1)?.options.data).toEqual({ password: 'secret' });
        finishLastVisit();
    });

    it('shows the last-owner error on the password field', () => {
        render(<Profile mustVerifyEmail={false} />);

        fireEvent.click(button('Delete my account'));
        fireEvent.change(screen.getByLabelText('Password'), {
            target: { value: 'secret' },
        });
        fireEvent.click(
            screen
                .getAllByRole('button', { name: 'Delete my account' })
                .at(-1)!,
        );

        const onError = visits.at(-1)?.options.onError as (
            errors: Record<string, string>,
        ) => void;
        const message =
            'You are the last owner of Acme. Make another member an owner first.';
        act(() => onError({ password: message }));

        expect(screen.getByLabelText('Password')).toHaveAccessibleDescription(
            `Type your password to confirm. ${message}`,
        );
        expect(screen.getByLabelText('Password')).toHaveValue('');
    });
});
