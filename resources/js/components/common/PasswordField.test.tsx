import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { PasswordField } from '@/components/common/PasswordField';

describe('PasswordField', () => {
    it('shows and hides the password, and does not send the form', () => {
        render(<PasswordField name="password" label="Password" />);
        const field = screen.getByLabelText('Password');
        expect(field).toHaveAttribute('type', 'password');

        const show = screen.getByRole('button', { name: 'Show the password' });
        // Tab goes to the input first, then to the button.
        expect(
            field.compareDocumentPosition(show) &
                Node.DOCUMENT_POSITION_FOLLOWING,
        ).toBeTruthy();
        expect(show).toHaveAttribute('type', 'button');
        fireEvent.click(show);
        expect(field).toHaveAttribute('type', 'text');

        fireEvent.click(
            screen.getByRole('button', { name: 'Hide the password' }),
        );
        expect(field).toHaveAttribute('type', 'password');
    });
});
