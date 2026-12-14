import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import TwoFactorChallenge from '@/pages/auth/TwoFactorChallenge';
import { setFormState } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

beforeEach(() => {
    setFormState();
});

describe('TwoFactorChallenge', () => {
    it('asks for the code from the app', () => {
        render(<TwoFactorChallenge />);

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'Two-factor authentication',
            }),
        ).toBeInTheDocument();
        const code = screen.getByLabelText('6-digit code');
        expect(code).toHaveAttribute('name', 'code');
        expect(code).toHaveAttribute('autocomplete', 'one-time-code');
        expect(code).toHaveAttribute('inputmode', 'numeric');
        expect(
            screen.getByRole('button', { name: 'Continue' }).closest('form'),
        ).toHaveAttribute('action', '/two-factor-challenge');
    });

    it('switches to a recovery code and moves the focus to its field', () => {
        render(<TwoFactorChallenge />);

        fireEvent.click(
            screen.getByRole('button', { name: 'Use a recovery code' }),
        );

        const recovery = screen.getByLabelText('Recovery code');
        expect(recovery).toHaveAttribute('name', 'recovery_code');
        expect(recovery).toHaveFocus();
        expect(screen.queryByLabelText('6-digit code')).not.toBeInTheDocument();

        fireEvent.click(
            screen.getByRole('button', { name: 'Use the code from the app' }),
        );
        expect(screen.getByLabelText('6-digit code')).toHaveFocus();
    });

    it('announces a wrong code and keeps Continue busy in flight', () => {
        setFormState({
            errors: {
                code: 'The provided two factor authentication code was invalid.',
            },
            processing: true,
        });
        render(<TwoFactorChallenge />);

        const code = screen.getByLabelText('6-digit code');
        expect(code).toHaveAttribute('aria-invalid', 'true');
        expect(code).toHaveFocus();
        expect(screen.getByRole('alert')).toHaveTextContent(
            'The provided two factor authentication code was invalid.',
        );
        expect(
            screen.getByRole('button', { name: 'Continue' }),
        ).toHaveAttribute('aria-busy', 'true');
    });
});
