import { fireEvent, render, screen } from '@testing-library/react';
import { beforeAll, describe, expect, it, vi } from 'vitest';

import { ReleaseCombobox } from '@/components/issues/list/ReleaseCombobox';

beforeAll(() => {
    // jsdom has no ResizeObserver and no scrollIntoView. cmdk calls both.
    globalThis.ResizeObserver ??= class {
        observe() {}
        unobserve() {}
        disconnect() {}
    };
    Element.prototype.scrollIntoView = vi.fn();
});

describe('ReleaseCombobox', () => {
    it('starts with the full list after a search', () => {
        const onChange = vi.fn();
        render(
            <ReleaseCombobox
                value={null}
                releases={['2026.12.1', '2026.11.9']}
                emptyText="Releases"
                onChange={onChange}
            />,
        );
        const open = () =>
            fireEvent.click(screen.getByRole('button', { name: /^Release/ }));
        const search = () => screen.getByPlaceholderText('Find a release');

        open();
        fireEvent.change(search(), { target: { value: '2026.12' } });
        expect(
            screen.queryByRole('option', { name: 'All releases' }),
        ).toBeNull();
        fireEvent.click(screen.getByRole('option', { name: '2026.12.1' }));
        expect(onChange).toHaveBeenCalledWith('2026.12.1');

        open();
        expect(search()).toHaveValue('');
        expect(
            screen.getByRole('option', { name: 'All releases' }),
        ).toBeInTheDocument();
    });
});
