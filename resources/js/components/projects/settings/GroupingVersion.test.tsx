import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { GroupingVersion } from '@/components/projects/settings/GroupingVersion';

describe('GroupingVersion', () => {
    it('says what a change does to the issues', () => {
        render(<GroupingVersion value="1" onChange={vi.fn()} />);

        const select = screen.getByRole('combobox', {
            name: 'Grouping version',
        });
        expect(select).toHaveValue('1');
        expect(select).toHaveAccessibleDescription(
            /the next event of an old error can make a new issue/,
        );
    });

    it('gives the new version', () => {
        const onChange = vi.fn();
        render(<GroupingVersion value="1" onChange={onChange} />);

        fireEvent.change(screen.getByRole('combobox'), {
            target: { value: '2' },
        });

        expect(onChange).toHaveBeenCalledWith('2');
    });

    it('is read-only for a member', () => {
        render(<GroupingVersion value="2" onChange={vi.fn()} disabled />);

        expect(screen.getByRole('combobox')).toBeDisabled();
    });
});
