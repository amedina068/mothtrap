import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { GeneralForm } from '@/components/projects/settings/GeneralForm';

const platforms = [
    { value: 'laravel', label: 'Laravel' },
    { value: 'node', label: 'Node.js' },
];

function renderForm(
    errors: { name?: string; platform?: string } = {},
    platform: string | null = 'node',
) {
    render(
        <GeneralForm
            data={{ name: 'Checkout API', platform }}
            errors={errors}
            onChange={vi.fn()}
            platforms={platforms}
        />,
    );
}

describe('GeneralForm', () => {
    it('marks the platform radios invalid when the platform has an error', () => {
        renderForm({ platform: 'The selected platform is invalid.' });

        const group = screen.getByRole('radiogroup', {
            name: 'What is your app?',
        });
        expect(group).toHaveAttribute('aria-invalid', 'true');
        expect(group).toHaveAccessibleDescription(
            'The setup guide opens with the steps for it. If you choose nothing, the first event sets it. The selected platform is invalid.',
        );
    });

    it('chooses nothing for a project with no platform', () => {
        renderForm({}, null);

        for (const radio of screen.getAllByRole('radio')) {
            expect(radio).not.toBeChecked();
        }
    });

    it('does not mark the radios invalid with no platform error', () => {
        renderForm();

        expect(
            screen.getByRole('radiogroup', { name: 'What is your app?' }),
        ).not.toHaveAttribute('aria-invalid');
    });
});
