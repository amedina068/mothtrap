import { HttpResponseError } from '@inertiajs/core';
import {
    cleanup,
    fireEvent,
    render,
    screen,
    waitFor,
} from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import Security from '@/pages/settings/Security';
import {
    finishLastVisit,
    resetVisits,
    setFormState,
    succeedLastForm,
    visits,
} from '@/test/inertia-mock';

const mocks = vi.hoisted(() => ({ request: vi.fn() }));

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@inertiajs/core', async (original) => ({
    ...(await original<typeof import('@inertiajs/core')>()),
    http: { getClient: () => ({ request: mocks.request }) },
}));

vi.mock('@/layouts/SettingsLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const SETUP_KEY = 'JBSWY3DPEHPK3PXP';
const CODES = ['abcde-12345', 'fghij-67890'];

/**
 * Answers the JSON requests of the setup endpoints. The recovery codes
 * never come from a request: the server sends them in a flash.
 */
function answerRequests(): void {
    mocks.request.mockImplementation(({ url }: { url: string }) => {
        const body: Record<string, unknown> = {
            '/user/two-factor-qr-code': { svg: '<svg></svg>', url: '' },
            '/user/two-factor-secret-key': { secretKey: SETUP_KEY },
        };

        return Promise.resolve({
            status: 200,
            data: JSON.stringify(body[url]),
            headers: {},
        });
    });
}

/** Ends the last router visit with success, the new page props and a flash. */
function succeedLastVisit(
    props: Record<string, unknown> = {},
    flash: Record<string, unknown> = {},
): void {
    finishLastVisit({ props: { twoFactorEnabled: false, ...props }, flash });
}

function button(name: string): HTMLElement {
    return screen.getByRole('button', { name });
}

beforeEach(() => {
    // useBackCloses restores the scroll position. jsdom has no scrolling.
    vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    setFormState();
    resetVisits();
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
        expect(visits.at(-1)).toMatchObject({
            url: '/user/two-factor-authentication',
            method: 'post',
        });
        succeedLastVisit();

        expect(
            await screen.findByRole('img', {
                name: 'QR code for the authenticator app',
            }),
        ).toBeInTheDocument();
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
        expect(visits).toHaveLength(1);
        expect(await screen.findByText(SETUP_KEY)).toBeInTheDocument();
    });

    it('says that the setup ended after a 404, and a new start sends a new enable request', async () => {
        const answer = mocks.request.getMockImplementation()!;
        mocks.request.mockImplementation((config: { url: string }) =>
            config.url === '/user/two-factor-secret-key'
                ? Promise.reject(
                      new HttpResponseError(
                          'Request failed with status 404',
                          { status: 404, data: '', headers: {} },
                          config.url,
                      ),
                  )
                : answer(config),
        );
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
        expect(await screen.findByText('The setup ended.')).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Try again' }),
        ).not.toBeInTheDocument();
        expect(button('Enter the code')).toBeDisabled();

        answerRequests();
        fireEvent.click(button('Cancel'));
        await waitFor(() =>
            expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
        );
        await new Promise((resolve) => setTimeout(resolve, 20));

        fireEvent.click(button('Turn on two-factor authentication'));
        expect(visits).toHaveLength(2);
        succeedLastVisit();
        expect(await screen.findByText(SETUP_KEY)).toBeInTheDocument();
    });

    it('says that the codes are not available when the flash has none', async () => {
        render(
            <Security canManageTwoFactor twoFactorEnabled passwordRules="" />,
        );

        fireEvent.click(button('Make new recovery codes'));
        fireEvent.click(button('Make new recovery codes'));
        succeedLastVisit({ twoFactorEnabled: true });

        expect(
            await screen.findByText(
                'The recovery codes are not available now.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Try again' }),
        ).not.toBeInTheDocument();
        expect(mocks.request).not.toHaveBeenCalled();
    });

    it('shows the recovery codes from the flash of the setup confirm', async () => {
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
        fireEvent.click(button('Enter the code'));
        succeedLastForm({
            props: { twoFactorEnabled: true },
            flash: { recovery_codes: CODES },
        });

        expect(
            await screen.findByRole('heading', {
                name: 'Save your recovery codes',
            }),
        ).toBeInTheDocument();
        expect(screen.getByText(CODES[0])).toBeInTheDocument();
        expect(screen.getByText(CODES[1])).toBeInTheDocument();
        expect(mocks.request).not.toHaveBeenCalledWith(
            expect.objectContaining({ url: '/user/two-factor-recovery-codes' }),
        );

        fireEvent.click(button('I saved the codes'));
        await waitFor(() =>
            expect(screen.queryByText(CODES[0])).not.toBeInTheDocument(),
        );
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
        expect(visits.at(-1)).toMatchObject({
            url: '/user/two-factor-authentication',
            method: 'delete',
        });
    });

    it('shows the new recovery codes from the flash one time after a regenerate', async () => {
        render(
            <Security canManageTwoFactor twoFactorEnabled passwordRules="" />,
        );

        fireEvent.click(button('Make new recovery codes'));
        screen.getByRole('alertdialog', { name: 'Make new recovery codes?' });
        fireEvent.click(button('Make new recovery codes'));
        expect(visits.at(-1)).toMatchObject({
            url: '/user/two-factor-recovery-codes',
            method: 'post',
        });
        succeedLastVisit({ twoFactorEnabled: true }, { recovery_codes: CODES });

        expect(await screen.findByText(CODES[0])).toBeInTheDocument();
        expect(screen.getByText(CODES[1])).toBeInTheDocument();
        expect(button('Copy the recovery codes')).toBeInTheDocument();
        expect(mocks.request).not.toHaveBeenCalled();

        fireEvent.click(button('I saved the codes'));
        await waitFor(() =>
            expect(screen.queryByText(CODES[0])).not.toBeInTheDocument(),
        );
    });
});
