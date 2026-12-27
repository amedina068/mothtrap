import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { PiiRules } from '@/components/projects/settings/PiiRules';

function renderRules(
    props: {
        error?: string;
        allowedError?: string;
        disabled?: boolean;
        useDefaults?: boolean;
        hideEmails?: boolean;
        onHideEmailsChange?: (value: boolean) => void;
        onRulesChange?: (rules: string[]) => void;
        onAllowedChange?: (names: string[]) => void;
    } = {},
) {
    render(
        <PiiRules
            useDefaults
            rules={['iban']}
            onDefaultsChange={vi.fn()}
            onRulesChange={vi.fn()}
            hideEmails={false}
            onHideEmailsChange={vi.fn()}
            allowed={['token_type']}
            onAllowedChange={vi.fn()}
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

    it('connects the hint and the server error to the allowed key input', () => {
        renderRules({ allowedError: 'An allowed key can have letters only.' });

        const input = screen.getByLabelText('Allowed keys');
        expect(input).toHaveAttribute('aria-invalid', 'true');
        expect(input).toHaveAccessibleDescription(
            /^Keys with these exact names are not hidden.*Do not add a key that can have a secret\. An allowed key can have letters only\.$/,
        );
        expect(screen.getByLabelText('Extra key words')).not.toHaveAttribute(
            'aria-invalid',
            'true',
        );
    });

    it('adds and removes an allowed key', () => {
        const onRulesChange = vi.fn();
        const onAllowedChange = vi.fn();
        renderRules({ onRulesChange, onAllowedChange });

        fireEvent.change(screen.getByLabelText('Allowed keys'), {
            target: { value: ' Session_Kind ' },
        });
        fireEvent.click(screen.getByRole('button', { name: 'Add the key' }));
        expect(onAllowedChange).toHaveBeenLastCalledWith([
            'token_type',
            'session_kind',
        ]);

        fireEvent.click(
            screen.getByRole('button', { name: 'Remove token_type' }),
        );
        expect(onAllowedChange).toHaveBeenLastCalledWith([]);
        expect(onRulesChange).not.toHaveBeenCalled();
    });

    it('turns on the switch for email addresses', () => {
        const onHideEmailsChange = vi.fn();
        renderRules({ onHideEmailsChange });

        const box = screen.getByLabelText('Hide email addresses');
        expect(box).not.toBeChecked();
        expect(box).toHaveAccessibleDescription(
            'Hides each address in new events. The email of the user and the tags stay.',
        );
        fireEvent.click(box);
        expect(onHideEmailsChange).toHaveBeenLastCalledWith(true);
    });

    it('links to the full list of the default rules', () => {
        renderRules();

        expect(
            screen.getByLabelText('Use the default rules'),
        ).toHaveAccessibleDescription(
            'Hides passwords, tokens, cookies and card numbers. Full list',
        );
        expect(screen.getByRole('link', { name: 'Full list' })).toHaveAttribute(
            'href',
            expect.stringContaining('docs/event-model.md#pii-rules'),
        );
    });

    it('needs the default rules to hide email addresses', () => {
        renderRules({ useDefaults: false, hideEmails: true });

        const box = screen.getByLabelText('Hide email addresses');
        expect(box).toBeDisabled();
        expect(box).not.toBeChecked();
    });

    it('shows a disabled input and no actions when read-only', () => {
        renderRules({ disabled: true });

        expect(screen.getByLabelText('Extra key words')).toBeDisabled();
        expect(screen.getByLabelText('Allowed keys')).toBeDisabled();
        expect(
            screen.queryByRole('button', { name: 'Add the key' }),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Add the word' }),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Remove iban' }),
        ).not.toBeInTheDocument();
    });
});
