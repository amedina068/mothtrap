import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Tokens from '@/pages/settings/Tokens';
import { resetInertiaMock, setFlash, submitted } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/SettingsLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const props = {
    tokens: [
        {
            id: 4,
            name: 'laptop',
            abilities: ['issues:read', 'issues:write'],
            created_at: '2026-12-01T10:00:00Z',
            last_used_at: null,
            expires_at: '2027-03-01T10:00:00Z',
            expired: false,
        },
    ],
    abilities: [
        'issues:read',
        'issues:write',
        'issues:delete',
        'projects:read',
        'projects:write',
        'releases:read',
        'releases:write',
    ],
    expiries: ['7d', '30d', '90d', '180d', '365d', 'never'],
    defaultExpiry: '90d',
    mothtrapUrl: 'https://mothtrap.example.com',
};

beforeEach(() => {
    resetInertiaMock();
});

describe('Tokens', () => {
    it('has one h1, a label on each input and no token value', () => {
        render(<Tokens {...props} />);

        expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1);
        expect(screen.getByRole('textbox', { name: /Name/ })).toBeVisible();
        expect(screen.getByRole('combobox', { name: /Expiry/ })).toHaveValue(
            '90d',
        );
        expect(
            screen.getByRole('checkbox', { name: /issues:read/ }),
        ).toBeChecked();
        expect(
            screen.getByRole('checkbox', { name: /issues:write/ }),
        ).not.toBeChecked();
        expect(
            screen.getByRole('checkbox', {
                name: /issues:delete.*You cannot undo a delete\. Do not give it to an AI agent\./,
            }),
        ).not.toBeChecked();
        expect(
            screen.getByRole('button', { name: 'Revoke token laptop' }),
        ).toBeVisible();
        expect(screen.getByText(/MOTHTRAP_TOKEN='<token>'/)).toBeVisible();
    });

    it('says that auth login reads the token from the standard input', () => {
        render(<Tokens {...props} />);

        const text = document.body.textContent ?? '';
        expect(text).toContain(
            'mothtrap auth login --with-token. The command reads the token from the standard input and stores it.',
        );
        expect(text).not.toContain('first release');
    });

    it('sends the form and shows the new value one time', () => {
        setFlash({ api_token: { id: 5, name: 'ci', value: '5|secret' } });
        render(<Tokens {...props} />);

        fireEvent.change(screen.getByRole('textbox', { name: /Name/ }), {
            target: { value: 'ci' },
        });
        fireEvent.click(
            screen.getByRole('checkbox', { name: /releases:write/ }),
        );
        fireEvent.click(screen.getByRole('button', { name: 'Create token' }));

        expect(submitted).toEqual([
            {
                name: 'ci',
                abilities: [
                    'issues:read',
                    'projects:read',
                    'releases:read',
                    'releases:write',
                ],
                expiry: '90d',
            },
        ]);
        expect(screen.getByText('Copy the token ci now.')).toBeVisible();
        expect(screen.getByText('5|secret')).toBeInTheDocument();

        fireEvent.click(screen.getByRole('button', { name: 'Done' }));
        expect(screen.queryByText('5|secret')).not.toBeInTheDocument();
    });
});
