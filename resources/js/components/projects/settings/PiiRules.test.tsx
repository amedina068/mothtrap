import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { PiiRules } from '@/components/projects/settings/PiiRules';

function renderRules(props: { error?: string; disabled?: boolean } = {}) {
    render(
        <PiiRules
            useDefaults
            rules={['iban']}
            onDefaultsChange={vi.fn()}
            onRulesChange={vi.fn()}
            {...props}
        />,
    );
}

const hint =
    'A key that contains one of these words gets the value [Filtered], for example iban or phone.';

describe('PiiRules', () => {
    it('connects the hint and the server error to the key word input', () => {
        renderRules({ error: 'A PII key word can have letters only.' });

        const input = screen.getByLabelText('Extra key words');
        expect(input).toHaveAttribute('aria-invalid', 'true');
        expect(input).toHaveAccessibleDescription(
            `${hint} A PII key word can have letters only.`,
        );
    });

    it('shows a disabled input and no actions when read-only', () => {
        renderRules({ disabled: true });

        expect(screen.getByLabelText('Extra key words')).toBeDisabled();
        expect(
            screen.queryByRole('button', { name: 'Add the word' }),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Remove iban' }),
        ).not.toBeInTheDocument();
    });
});
