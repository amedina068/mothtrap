import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { FilterChips } from '@/components/issues/list/FilterChips';
import { TimeControls } from '@/components/issues/list/TimeControls';
import type { IssueFilters } from '@/lib/issue-filters';
import {
    DEFAULT_ISSUE_FILTERS,
    toLocalTime,
    toUtcTime,
} from '@/lib/issue-filters';

function filters(changes: Partial<IssueFilters> = {}): IssueFilters {
    return { ...DEFAULT_ISSUE_FILTERS, ...changes };
}

describe('TimeControls', () => {
    it('does not send an end before the start', () => {
        const onChange = vi.fn();
        render(
            <TimeControls
                filters={filters({ from: '2027-01-10T12:00' })}
                onChange={onChange}
            />,
        );

        const to = screen.getByLabelText('To');
        fireEvent.change(to, {
            target: { value: toLocalTime('2027-01-09T12:00') },
        });
        fireEvent.blur(to);

        expect(onChange).not.toHaveBeenCalled();
        expect(screen.getByText('To must be after From')).toBeInTheDocument();
        expect(to).toHaveAttribute('aria-invalid', 'true');
    });

    it('sends the time on Enter and keeps the focus, also after the URL changes', () => {
        const onChange = vi.fn();
        const { rerender } = render(
            <TimeControls
                filters={filters({ from: '2027-01-10T12:00' })}
                onChange={onChange}
            />,
        );
        const to = screen.getByLabelText('To');
        const local = toLocalTime('2027-01-11T08:30');

        to.focus();
        fireEvent.change(to, { target: { value: local } });
        fireEvent.keyDown(to, { key: 'Enter' });

        expect(onChange).toHaveBeenCalledWith(
            filters({ from: '2027-01-10T12:00', to: toUtcTime(local) }),
        );
        rerender(
            <TimeControls
                filters={filters({
                    from: '2027-01-10T12:00',
                    to: '2027-01-11T08:30',
                })}
                onChange={onChange}
            />,
        );
        expect(screen.getByLabelText('To')).toBe(to);
        expect(to).toHaveFocus();
    });

    it('closes the range when the filters are cleared', () => {
        const { rerender } = render(
            <TimeControls
                filters={filters({ from: '2027-01-10T12:00' })}
                onChange={vi.fn()}
            />,
        );

        rerender(<TimeControls filters={filters()} onChange={vi.fn()} />);

        expect(screen.queryByLabelText('From')).not.toBeInTheDocument();
    });

    it('shows the local time in the chip, as the field does', () => {
        render(
            <FilterChips
                filters={filters({ from: '2027-01-10T12:00' })}
                onChange={vi.fn()}
                fallbackFocus={{ current: null }}
            />,
        );

        expect(
            screen.getByText(toLocalTime('2027-01-10T12:00').replace('T', ' ')),
        ).toBeInTheDocument();
    });

    it('shows the path that the search of the URL uses', () => {
        render(
            <FilterChips
                filters={filters({ url: 'https://shop.test/orders/5/refund' })}
                urlPath="/orders/{id}/refund"
                onChange={vi.fn()}
                fallbackFocus={{ current: null }}
            />,
        );

        expect(screen.getByText('/orders/{id}/refund')).toBeInTheDocument();
    });
});
