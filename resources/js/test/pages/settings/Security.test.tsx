import {
    act,
    cleanup,
    fireEvent,
    render,
    screen,
    waitFor,
} from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import Security from '@/pages/settings/Security';
import { setFormState } from '@/test/inertia-mock';

type Visit = {
    onSuccess?: (page: { props: Record<string, unknown> }) => void;
    onFinish?: () => void;
};

const mocks = vi.hoisted(() => ({
    visit: vi.fn(),
    request: vi.fn(),
}));

vi.mock('@inertiajs/react', async () => ({
    ...(await import('@/test/inertia-mock')),
    router: { visit: mocks.visit, reload: vi.fn() },
}));

vi.mock('@inertiajs/core', async (original) => ({
    ...(await original<typeof import('@inertiajs/core')>()),
    http: { getClient: () => ({ request: mocks.request }) },
}));

vi.mock('@/layouts/SettingsLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const SETUP_KEY = 'JBSWY3DPEHPK3PXP';
const CODES = ['abcde-12345', 'fghij-67890'];

/** Answers the JSON requests of the two-factor endpoints. */
function answerRequests(): void {
    mocks.request.mockImplementation(({ url }: { url: string }) => {
        const body: Record<string, unknown> = {
            '/user/two-factor-qr-code': { svg: '<svg></svg>', url: '' },
            '/user/two-factor-secret-key': { secretKey: SETUP_KEY },
            '/user/two-factor-recovery-codes': CODES,
        };

        return Promise.resolve({
            status: 200,
            data: JSON.stringify(body[url]),
            headers: {},
        });
    });
}

/** Ends the last router visit with success and the new page props. */
function succeedLastVisit(props: Record<string, unknown> = {}): void {
    const options = mocks.visit.mock.lastCall?.[1] as Visit;
    act(() => {
        options.onSuccess?.({ props: { twoFactorEnabled: false, ...props } });
        options.onFinish?.();
    });
}

function button(name: string): HTMLElement {
    return screen.getByRole('button', { name });
}

beforeEach(() => {
    // useBackCloses restores the scroll position. jsdom has no scrolling.
    vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    setFormState();
    mocks.visit.mockReset();
    mocks.request.mockReset();
    answerRequests();
});

// A dialog that closes with the page goes back one history entry after a
// timeout (useBackCloses). Let that popstate pass before the next test.
afterEach(async () => {
    cleanup();
    await new Promise((resolve) => setTimeout(resolve, 20));
});

describe('Security', () => {
    it('has one h1 and the password form', () => {
        render(
            <Security
                canManageTwoFactor={false}
                passwordRules="minlength: 8;"
            />,
        );

        expect(
            screen.getByRole('heading', { level: 1, name: 'Security' }),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('Current password')).toHaveAttribute(
            'autocomplete',
            'current-password',
        );
        expect(screen.getByLabelText('New password')).toHaveAttribute(
            'autocomplete',
            'new-password',
        );
        expect(screen.getByLabelText('New password')).toHaveAttribute(
            'passwordrules',
            'minlength: 8;',
        );
        expect(button('Change the password').closest('form')?.action).toContain(
            '/settings/password',
        );
        expect(
            screen.queryByRole('heading', {
                name: 'Two-factor authentication',
            }),
        ).not.toBeInTheDocument();
    });

    it('connects a password error to its field and announces it', () => {
        setFormState({
            errors: { current_password: 'The password is incorrect.' },
        });
        render(
            <Security
                canManageTwoFactor={false}
                passwordRules="minlength: 8;"
            />,
        );

        const field = screen.getByLabelText('Current password');
        expect(field).toHaveAttribute('aria-invalid', 'true');
        expect(field).toHaveAccessibleDescription('The password is incorrect.');
        expect(screen.getByRole('alert')).toHaveTextContent(
            'The password is incorrect.',
        );
    });

    it('starts the setup and shows the QR code with the setup key as text', async () => {
        render(
            <Security
                passwordRules=""
                canManageTwoFactor
                twoFactorEnabled={false}
                requiresConfirmation
            />,
        );

        expect(
            screen.getByText('Two-factor authentication is off.'),
        ).toBeInTheDocument();
        fireEvent.click(button('Turn on two-factor authentication'));
        expect(mocks.visit.mock.lastCall?.[0]).toMatchObject({
            url: '/user/two-factor-authentication',
            method: 'post',
        });
        succeedLastVisit();

        const qr = await screen.findByRole('img', { name: /QR code/ });
        expect(qr).toHaveAccessibleName(
            `QR code for the setup key ${SETUP_KEY}`,
        );
        expect(screen.getByText(SETUP_KEY)).toBeInTheDocument();
        expect(button('Copy the setup key')).toBeInTheDocument();
        expect(screen.getByText(/Google Authenticator/)).toBeInTheDocument();
        expect(
            screen.getByRole('link', {
                name: /Read a guide to two-factor authentication/,
            }),
        ).toHaveAttribute('href', expect.stringMatching(/^https:\/\//));

        fireEvent.click(button('Enter the code'));
        const code = screen.getByLabelText('6-digit code');
        expect(code).toHaveAttribute('autocomplete', 'one-time-code');
        expect(code).toHaveAttribute('inputmode', 'numeric');
        expect(button('Confirm the code').closest('form')?.action).toContain(
            '/user/confirmed-two-factor-authentication',
        );
    });

    it('drops the setup key on close and reopens the same setup with no new request', async () => {
        render(
            <Security
                passwordRules=""
                canManageTwoFactor
                twoFactorEnabled={false}
                requiresConfirmation
            />,
        );

        fireEvent.click(button('Turn on two-factor authentication'));
        succeedLastVisit();
        await screen.findByText(SETUP_KEY);

        fireEvent.click(button('Cancel'));
        await waitFor(() =>
            expect(screen.queryByText(SETUP_KEY)).not.toBeInTheDocument(),
        );
        // The closed dialog goes back one history entry first.
        await new Promise((resolve) => setTimeout(resolve, 20));

        fireEvent.click(button('Turn on two-factor authentication'));
        expect(mocks.visit).toHaveBeenCalledTimes(1);
        expect(await screen.findByText(SETUP_KEY)).toBeInTheDocument();
    });

    it('does not open the setup when the account already has two-factor on', () => {
        render(
            <Security
                passwordRules=""
                canManageTwoFactor
                twoFactorEnabled={false}
                requiresConfirmation
            />,
        );

        fireEvent.click(button('Turn on two-factor authentication'));
        succeedLastVisit({ twoFactorEnabled: true });

        expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
        expect(mocks.request).not.toHaveBeenCalled();
    });

    it('asks before it turns two-factor off', () => {
        render(
            <Security canManageTwoFactor twoFactorEnabled passwordRules="" />,
        );

        expect(
            screen.getByText('Two-factor authentication is on.'),
        ).toBeInTheDocument();
        fireEvent.click(button('Turn off two-factor authentication'));

        const dialog = screen.getByRole('alertdialog', {
            name: 'Turn off two-factor authentication?',
        });
        expect(dialog).toHaveTextContent('Your recovery codes stop working.');
        expect(button('Cancel')).toHaveFocus();

        fireEvent.click(button('Turn off two-factor authentication'));
        expect(mocks.visit.mock.lastCall?.[0]).toMatchObject({
            url: '/user/two-factor-authentication',
            method: 'delete',
        });
    });

    it('shows the new recovery codes one time after a confirm', async () => {
        render(
            <Security canManageTwoFactor twoFactorEnabled passwordRules="" />,
        );

        fireEvent.click(button('Make new recovery codes'));
        screen.getByRole('alertdialog', { name: 'Make new recovery codes?' });
        fireEvent.click(button('Make new recovery codes'));
        expect(mocks.visit.mock.lastCall?.[0]).toMatchObject({
            url: '/user/two-factor-recovery-codes',
            method: 'post',
        });
        succeedLastVisit({ twoFactorEnabled: true });

        expect(await screen.findByText(CODES[0])).toBeInTheDocument();
        expect(screen.getByText(CODES[1])).toBeInTheDocument();
        expect(button('Copy the recovery codes')).toBeInTheDocument();

        fireEvent.click(button('I saved the codes'));
        await waitFor(() =>
            expect(screen.queryByText(CODES[0])).not.toBeInTheDocument(),
        );
    });

    it('offers a retry when the recovery codes do not load', async () => {
        mocks.request.mockRejectedValueOnce(new Error('offline'));
        render(
            <Security canManageTwoFactor twoFactorEnabled passwordRules="" />,
        );

        fireEvent.click(button('Make new recovery codes'));
        fireEvent.click(button('Make new recovery codes'));
        succeedLastVisit({ twoFactorEnabled: true });

        expect(await screen.findByRole('alert')).toHaveTextContent(
            'The recovery codes did not load.',
        );
        fireEvent.click(button('Try again'));
        expect(await screen.findByText(CODES[0])).toBeInTheDocument();
    });
});
