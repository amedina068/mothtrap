import { act, fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { SLOW_AFTER_MS } from '@/hooks/use-leave-for';
import GithubManifest from '@/pages/integrations/GithubManifest';
import { resetInertiaMock } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

function show(
    organization: string | null = 'acme',
    returnUrl = window.location.origin,
) {
    render(
        <GithubManifest
            action="https://github.com/organizations/acme/settings/apps/new?state=s"
            manifest="{}"
            details={{
                host: 'github.com',
                organization,
                name: 'Mothtrap errors.example.com',
                reachable: true,
                return_url: returnUrl,
            }}
            permissions={[
                {
                    name: 'Contents',
                    access: 'read',
                    reason: 'Reads the commits.',
                },
            ]}
            expires_in={600}
        />,
    );
}

beforeEach(() => {
    resetInertiaMock();
    vi.useFakeTimers();
});

afterEach(() => {
    vi.useRealTimers();
});

describe('the page before GitHub', () => {
    it('shows who must log in and why the app asks for each permission', () => {
        show();

        expect(
            screen.getByText(/Log in with an account that is an owner of acme/),
        ).toBeInTheDocument();
        expect(screen.getByText('Reads the commits.')).toBeInTheDocument();
    });

    it('gives the personal account no organization text', () => {
        show(null);

        expect(screen.getByText('Your personal account')).toBeInTheDocument();
        expect(screen.queryByText(/404/)).toBeNull();
    });

    it('sends the form one time, then helps when GitHub is slow', () => {
        show();
        const submits = vi.fn((event: Event) => event.preventDefault());
        document.addEventListener('submit', submits);

        fireEvent.click(
            screen.getByRole('button', { name: 'Continue to GitHub' }),
        );
        const opening = screen.getByRole('button', { name: 'Opening GitHub' });
        expect(opening).toHaveAttribute('aria-busy', 'true');
        fireEvent.click(opening);
        expect(submits).toHaveBeenCalledTimes(1);

        act(() => void vi.advanceTimersByTime(SLOW_AFTER_MS));
        expect(screen.getByRole('alert')).toHaveTextContent(
            'GitHub did not open yet.',
        );
        expect(
            screen.getByRole('button', { name: 'Continue to GitHub' }),
        ).toBeEnabled();
        document.removeEventListener('submit', submits);
    });

    it('gives the time of the end of the setup', () => {
        vi.setSystemTime(new Date(2026, 11, 23, 15, 40));
        show();

        expect(screen.getByText(/Finish before 3:50 PM\./)).toBeInTheDocument();
    });

    it('does not continue from another address than APP_URL', () => {
        show('acme', 'https://errors.example.com');

        const button = screen.getByRole('button', {
            name: 'Continue to GitHub',
        });
        expect(button).toBeDisabled();
        expect(button).toHaveAccessibleDescription(
            'Open Mothtrap at the address in APP_URL to continue.',
        );
    });
});
