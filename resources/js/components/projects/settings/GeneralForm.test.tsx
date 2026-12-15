import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { GeneralForm } from '@/components/projects/settings/GeneralForm';

const platforms = [
    { value: 'laravel', label: 'Laravel' },
    { value: 'node', label: 'Node.js' },
];

function renderForm(errors: { name?: string; platform?: string } = {}) {
    render(
        <GeneralForm
            data={{ name: 'Checkout API', platform: 'node' }}
            errors={errors}
            onChange={vi.fn()}
            platforms={platforms}
        />,
    );
}

describe('GeneralForm', () => {
    it('marks the platform radios invalid when the platform has an error', () => {
        renderForm({ platform: 'The selected platform is invalid.' });

        const group = screen.getByRole('radiogroup', { name: 'Platform' });
        expect(group).toHaveAttribute('aria-invalid', 'true');
        expect(group).toHaveAccessibleDescription(
            'The platform picks the SDK snippets of the setup guide. The selected platform is invalid.',
        );
    });

    it('does not mark the radios invalid with no platform error', () => {
        renderForm();

        expect(
            screen.getByRole('radiogroup', { name: 'Platform' }),
        ).not.toHaveAttribute('aria-invalid');
    });
});
