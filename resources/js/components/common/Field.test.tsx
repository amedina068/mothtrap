import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { Field } from '@/components/common/Field';

describe('Field', () => {
    it('labels the input and connects the hint and the error to it', () => {
        render(
            <Field
                name="project"
                label="First project"
                hint="A project receives the errors of one app."
                error="The name is too long."
                labelAddon={<a href="/help">Help</a>}
                defaultValue="My app"
                required
            />,
        );

        const input = screen.getByLabelText('First project');
        expect(input).toHaveAttribute('name', 'project');
        expect(input).toHaveValue('My app');
        expect(input).toBeRequired();
        expect(input).toHaveAttribute('aria-invalid', 'true');
        expect(input).toHaveAccessibleDescription(
            'A project receives the errors of one app. The name is too long.',
        );
        expect(screen.getByRole('link', { name: 'Help' })).toBeInTheDocument();
    });

    it('is valid and has no description with no hint and no error', () => {
        render(<Field name="email" label="Email address" type="email" />);

        const input = screen.getByLabelText('Email address');
        expect(input).not.toHaveAttribute('aria-invalid');
        expect(input).not.toHaveAttribute('aria-describedby');
        expect(input).toHaveAttribute('type', 'email');
    });
});
