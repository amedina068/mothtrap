import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { SecretField } from '@/components/setup/SecretField';

const DSN = 'https://key@example.com/1';

describe('SecretField', () => {
    it('shows the value with a copy button that names the value', () => {
        render(
            <SecretField label="Sentry DSN" hint="Sentry SDKs" value={DSN} />,
        );

        const group = screen.getByRole('group', { name: 'Sentry DSN' });
        expect(group).toHaveTextContent('Sentry SDKs');
        expect(screen.getByText(DSN)).toHaveAttribute('title', DSN);
        expect(
            screen.getByRole('button', { name: 'Copy the Sentry DSN' }),
        ).toBeInTheDocument();
    });

    it('shows the missing text and no copy button when the value is null', () => {
        render(
            <SecretField
                label="Rollbar browser token"
                value={null}
                missing={<button type="button">Create browser token</button>}
            />,
        );

        expect(
            screen.getByRole('button', { name: 'Create browser token' }),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: /^Copy/ }),
        ).not.toBeInTheDocument();
    });

    it('says "Not available." when the value is null and no text is given', () => {
        render(<SecretField label="Sentry DSN" value={null} />);

        expect(screen.getByText('Not available.')).toBeInTheDocument();
    });
});
