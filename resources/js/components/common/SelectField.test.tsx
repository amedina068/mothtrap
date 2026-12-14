import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { SelectField } from '@/components/common/SelectField';
import { NativeSelectOption } from '@/components/ui/native-select';

describe('SelectField', () => {
    it('labels the select and connects the hint and the error to it', () => {
        render(
            <SelectField
                name="type"
                label="Type"
                hint="The type is fixed after the create."
                error="Choose a type."
                labelAddon={<a href="/help">Help</a>}
                defaultValue="slack"
            >
                <NativeSelectOption value="email">Email</NativeSelectOption>
                <NativeSelectOption value="slack">Slack</NativeSelectOption>
            </SelectField>,
        );

        const select = screen.getByRole('combobox', { name: 'Type' });
        expect(select).toHaveAttribute('id', 'type');
        expect(select).toHaveAttribute('name', 'type');
        expect(select).toHaveValue('slack');
        expect(select).toHaveAttribute('aria-invalid', 'true');
        expect(select).toHaveAccessibleDescription(
            'The type is fixed after the create. Choose a type.',
        );
        expect(screen.getByRole('link', { name: 'Help' })).toBeInTheDocument();
    });

    it('is valid and has no description with no hint and no error', () => {
        render(
            <SelectField name="level" id="rule-level" label="Level">
                <NativeSelectOption value="error">Error</NativeSelectOption>
            </SelectField>,
        );

        const select = screen.getByRole('combobox', { name: 'Level' });
        expect(select).toHaveAttribute('id', 'rule-level');
        expect(select).not.toHaveAttribute('aria-invalid');
        expect(select).not.toHaveAttribute('aria-describedby');
    });
});
