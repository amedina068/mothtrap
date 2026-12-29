import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import AcceptInvitation from '@/pages/auth/AcceptInvitation';
import ConfirmPassword from '@/pages/auth/ConfirmPassword';
import ForgotPassword from '@/pages/auth/ForgotPassword';
import Login from '@/pages/auth/Login';
import SsoFailed from '@/pages/auth/SsoFailed';
import Profile from '@/pages/settings/Profile';
import Security from '@/pages/settings/Security';
import {
    resetInertiaMock,
    setFormState,
    setPageProps,
    visits,
} from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/SettingsLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const SSO_URL = 'https://errors.example.com/auth/oidc/redirect';

beforeEach(() => {
    resetInertiaMock();
    setFormState();
    window.history.replaceState(null, '', '/login');
});

describe('Login with single sign-on', () => {
    it('has one button and a link to the password form', () => {
        render(<Login canResetPassword ssoUrl={SSO_URL} />);

        expect(
            screen.getByRole('link', { name: 'Log in with single sign-on' }),
        ).toHaveAttribute('href', SSO_URL);
        expect(document.body).toHaveTextContent(
            'Only the instance owner can use a password.',
        );
        expect(
            screen.getByRole('link', { name: 'Use a password' }),
        ).toHaveAttribute('href', '/login?password=1');
        expect(screen.queryByLabelText('Password')).toBeNull();
    });

    it('shows the password form for the query', () => {
        window.history.replaceState(null, '', '/login?password=1');
        render(<Login canResetPassword ssoUrl={SSO_URL} />);

        expect(screen.getByLabelText('Password')).toBeRequired();
        expect(document.body).toHaveTextContent(
            'Only the instance owner can use a password.',
        );
        expect(
            screen.getByRole('link', { name: 'log in with single sign-on' }),
        ).toHaveAttribute('href', SSO_URL);
    });

    it('shows the error of an old login link', () => {
        setPageProps({ errors: { email: 'This login link expired.' } });
        render(<Login canResetPassword ssoUrl={SSO_URL} />);

        expect(screen.getByRole('alert')).toHaveTextContent(
            'This login link expired.',
        );
    });

    it('says nothing about single sign-on when it is off', () => {
        render(<Login canResetPassword ssoUrl={null} />);

        expect(document.body).not.toHaveTextContent(/single sign-on|owner/i);
        expect(screen.getByLabelText('Password')).toBeRequired();
    });
});

describe('SsoFailed', () => {
    it('says what happened and what to do', () => {
        render(
            <SsoFailed
                title="You have no access"
                message="Ask an admin of Acme for an invitation."
                loginUrl={SSO_URL}
            />,
        );

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'You have no access',
            }),
        ).toBeInTheDocument();
        expect(document.body).toHaveTextContent(
            'Ask an admin of Acme for an invitation.',
        );
        expect(screen.getByRole('link', { name: 'Try again' })).toHaveAttribute(
            'href',
            SSO_URL,
        );
    });

    it('offers another account when the same one gets the same answer', () => {
        const url = `${SSO_URL}?retry=1&account=other`;
        render(
            <SsoFailed
                title="You have no access"
                message="Ask an admin of Acme for an invitation."
                loginUrl={url}
                needsOtherAccount
                accountHint="Log out there first."
            />,
        );

        expect(document.body).toHaveTextContent('Log out there first.');

        expect(
            screen.getByRole('link', { name: 'Log in with another account' }),
        ).toHaveAttribute('href', url);
        expect(screen.queryByRole('link', { name: 'Try again' })).toBeNull();
    });
});

describe('ConfirmPassword with single sign-on', () => {
    it('carries the page to open and the action in both forms', () => {
        const { container } = render(
            <ConfirmPassword
                canUsePassword
                canUseSso
                returnTo="/settings/profile"
                interrupted
            />,
        );

        const forms = [...container.querySelectorAll('form')];
        expect(forms).toHaveLength(2);
        for (const form of forms) {
            const data = new FormData(form);
            expect(data.get('return')).toBe('/settings/profile');
            expect(data.get('interrupted')).toBe('1');
        }
    });

    it('sends no page and no action when nothing waits', () => {
        const { container } = render(<ConfirmPassword canUseSso />);

        expect(container.querySelector('input[type="hidden"]')).toBeNull();
    });

    it('has no password field for a user with no password', () => {
        setPageProps({ errors: { sso: 'You used another account.' } });
        render(<ConfirmPassword canUsePassword={false} canUseSso />);

        expect(screen.queryByLabelText('Password')).toBeNull();
        expect(
            screen
                .getByRole('button', { name: 'Confirm with single sign-on' })
                .closest('form'),
        ).toHaveAttribute('action', '/auth/oidc/confirm');
        expect(document.body).toHaveTextContent('You used another account.');
    });

    it('gives the instance owner both ways', () => {
        render(<ConfirmPassword canUsePassword canUseSso />);

        expect(screen.getByLabelText('Password')).toBeRequired();
        expect(
            screen.getByRole('button', { name: 'Confirm with single sign-on' }),
        ).toBeVisible();
    });
});

describe('The other pages with single sign-on', () => {
    it('gives a guest with an invitation the button and no form', () => {
        window.history.replaceState(null, '', '/invitations/the-token');
        render(
            <AcceptInvitation
                invitation={{
                    email: 'dev@example.com',
                    role: 'admin',
                    organization: 'Example Inc',
                    expires_at: '2099-01-01T00:00:00Z',
                }}
                mode="sso"
            />,
        );

        expect(screen.queryByLabelText('Your name')).toBeNull();
        expect(
            screen
                .getByRole('button', { name: 'Log in with single sign-on' })
                .closest('form'),
        ).toHaveAttribute('action', '/invitations/the-token');
    });

    it('tells who can reset a password', () => {
        render(<ForgotPassword ownerOnly />);

        expect(document.body).toHaveTextContent(
            'If you are the instance owner, enter your email address to get a reset link.',
        );
    });

    it('shows the email of a member as text and says why', () => {
        setPageProps({
            auth: { user: { name: 'Ada', email: 'ada@example.com' } },
        });
        const { container } = render(
            <Profile
                mustVerifyEmail={false}
                confirmsOnPage
                canChangeEmail={false}
            />,
        );

        expect(screen.getByLabelText('Name')).toBeRequired();
        expect(screen.queryByLabelText('Email address')).toBeNull();
        expect(screen.getByText('ada@example.com')).toBeVisible();
        expect(document.body).toHaveTextContent(
            'ask the person who installed Mothtrap',
        );
        const form = container.querySelector('form')!;
        expect(new FormData(form).get('email')).toBe('ada@example.com');
    });

    it('shows no password form on the security page', () => {
        render(
            <Security
                canManageTwoFactor
                passwordRules="minlength: 12;"
                canUsePassword={false}
            />,
        );

        expect(screen.queryByLabelText('Current password')).toBeNull();
        expect(document.body).toHaveTextContent(
            'Mothtrap accepts no password for your account.',
        );
    });

    it('asks for no password on the profile page', () => {
        render(<Profile mustVerifyEmail={false} confirmsOnPage />);

        fireEvent.change(screen.getByLabelText('Email address'), {
            target: { value: 'new@example.com' },
        });
        expect(screen.queryByLabelText('Current password')).toBeNull();

        fireEvent.click(
            screen.getByRole('button', { name: 'Delete my account' }),
        );
        expect(screen.queryByLabelText('Password')).toBeNull();
        fireEvent.click(
            screen
                .getAllByRole('button', { name: 'Delete my account' })
                .at(-1)!,
        );
        expect(visits).toHaveLength(1);
    });
});
