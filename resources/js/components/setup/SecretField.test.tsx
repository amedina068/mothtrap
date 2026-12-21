import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { SecretField } from '@/components/setup/SecretField';

const KEY = 'mtp_0123456789abcdef0123456789abcdef';

describe('SecretField', () => {
    it('shows the value with a copy button that names the value', () => {
        render(
            <SecretField
                label="Mothtrap browser key"
                hint="@mothtrap/browser"
                value={KEY}
            />,
        );

        const group = screen.getByRole('group', {
            name: 'Mothtrap browser key',
        });
        expect(group).toHaveTextContent('@mothtrap/browser');
        expect(screen.getByText(KEY)).toHaveAttribute('title', KEY);
        expect(
            screen.getByRole('button', {
                name: 'Copy the Mothtrap browser key',
            }),
        ).toBeInTheDocument();
    });

    it('shows the missing text and no copy button when the value is null', () => {
        render(
            <SecretField
                label="Mothtrap browser key"
                value={null}
                missing={<button type="button">Open the keys page</button>}
            />,
        );

        expect(
            screen.getByRole('button', { name: 'Open the keys page' }),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: /^Copy/ }),
        ).not.toBeInTheDocument();
    });

    it('says "Not available." when the value is null and no text is given', () => {
        render(<SecretField label="Mothtrap URL" value={null} />);

        expect(screen.getByText('Not available.')).toBeInTheDocument();
    });
});
