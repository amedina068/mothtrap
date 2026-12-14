import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { AuthForm } from '@/components/common/AuthForm';
import { Field } from '@/components/common/Field';
import { setFormState } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

beforeEach(() => {
    setFormState();
});

describe('AuthForm', () => {
    it('puts the error alert first and gives the state to the fields', () => {
        setFormState({
            errors: { email: 'The email address is not valid.' },
            processing: true,
        });
        render(
            <AuthForm action="/forgot-password" method="post">
                {({ errors, processing }) => (
                    <>
                        <Field
                            name="email"
                            label="Email address"
                            error={errors.email}
                        />
                        <p>{processing ? 'Busy' : 'Ready'}</p>
                    </>
                )}
            </AuthForm>,
        );

        const form = screen.getByRole('alert').parentElement!;
        expect(form).toHaveAttribute('action', '/forgot-password');
        expect(form).toHaveClass('flex', 'flex-col', 'gap-6');
        expect(form.firstElementChild).toBe(screen.getByRole('alert'));
        expect(screen.getByRole('alert')).toHaveTextContent(
            'The email address is not valid.',
        );
        expect(screen.getByLabelText('Email address')).toHaveFocus();
        expect(screen.getByText('Busy')).toBeInTheDocument();
    });
});
