import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { Field } from '@/components/common/Field';
import { FormErrorAlert } from '@/components/common/FormErrorAlert';

type Errors = Partial<Record<string, string>>;

function LoginForm({ errors }: { errors: Errors }) {
    return (
        <form>
            <FormErrorAlert errors={errors} />
            <Field name="email" label="Email address" error={errors.email} />
            <Field name="password" label="Password" error={errors.password} />
            <button type="submit">Log in</button>
        </form>
    );
}

describe('FormErrorAlert', () => {
    it('is an empty alert and keeps the focus when the form has no error', () => {
        render(<LoginForm errors={{}} />);
        screen.getByRole('button', { name: 'Log in' }).focus();

        expect(screen.getByRole('alert')).toBeEmptyDOMElement();
        expect(screen.getByRole('button', { name: 'Log in' })).toHaveFocus();
    });

    it('announces the errors and moves the focus to the first invalid field', () => {
        const { rerender } = render(<LoginForm errors={{}} />);
        screen.getByRole('button', { name: 'Log in' }).focus();

        // The server order is not the order of the fields on the page.
        rerender(
            <LoginForm
                errors={{
                    password: 'The password is too short.',
                    email: 'The email address is not valid.',
                }}
            />,
        );

        expect(screen.getByRole('alert')).toHaveTextContent(
            'The password is too short. The email address is not valid.',
        );
        expect(screen.getByLabelText('Email address')).toHaveFocus();
    });

    it('moves the focus again after the same error comes back', () => {
        const error = 'These credentials do not match our records.';
        const { rerender } = render(<LoginForm errors={{ email: error }} />);
        screen.getByRole('button', { name: 'Log in' }).focus();
        const firstMessage = within(screen.getByRole('alert')).getByText(error);

        rerender(<LoginForm errors={{ email: error }} />);

        expect(screen.getByLabelText('Email address')).toHaveFocus();
        // A new node, so a screen reader reads the same text again.
        const secondMessage = within(screen.getByRole('alert')).getByText(
            error,
        );
        expect(secondMessage).not.toBe(firstMessage);
    });
});
