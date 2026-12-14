import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { KeyValueTable } from '@/components/common/KeyValueTable';

describe('KeyValueTable', () => {
    it('shows the keys as code, and as words with plainKeys', () => {
        const { rerender } = render(<KeyValueTable data={{ user_id: 7 }} />);
        expect(screen.getByRole('term')).toHaveClass('font-mono');

        rerender(<KeyValueTable data={[['User', 7]]} plainKeys />);
        expect(screen.getByRole('term')).not.toHaveClass('font-mono');
    });

    it('mutes a value that the SDK filtered', () => {
        render(<KeyValueTable data={{ password: '[Filtered]' }} />);

        expect(screen.getByRole('definition')).toHaveClass('italic');
    });

    it('shows an object value as indented JSON text', () => {
        render(<KeyValueTable data={{ cart: { id: 1 } }} />);

        expect(screen.getByRole('definition').textContent).toBe(
            '{\n  "id": 1\n}',
        );
    });

    it('says "No data." for no rows', () => {
        render(<KeyValueTable data={{}} />);

        expect(screen.getByText('No data.')).toBeInTheDocument();
    });
});
