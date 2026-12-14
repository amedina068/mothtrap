import { act, renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { useIssueSelection } from '@/components/issues/list/useIssueSelection';

type Props = { ids: number[]; filtersKey: string };

function setup(ids = [1, 2, 3], filtersKey = 'status=unresolved') {
    return renderHook(
        ({ ids, filtersKey }: Props) => useIssueSelection(ids, filtersKey),
        { initialProps: { ids, filtersKey } },
    );
}

function selected(set: ReadonlySet<number>): number[] {
    return [...set].sort();
}

describe('useIssueSelection', () => {
    it('selects and unselects one issue', () => {
        const { result } = setup();

        act(() => result.current.toggle(2, true));
        act(() => result.current.toggle(3, true));
        act(() => result.current.toggle(2, false));

        expect(selected(result.current.selected)).toEqual([3]);
    });

    it('selects all issues of the page, then none', () => {
        const { result } = setup();

        act(() => result.current.toggleAll(true));
        expect(selected(result.current.selected)).toEqual([1, 2, 3]);

        act(() => result.current.toggleAll(false));
        expect(result.current.selected.size).toBe(0);
    });

    it('removes the ids that leave the page after a reload', () => {
        const { result, rerender } = setup();
        act(() => result.current.toggleAll(true));

        rerender({ ids: [1, 3, 4], filtersKey: 'status=unresolved' });

        expect(selected(result.current.selected)).toEqual([1, 3]);
    });

    it('does not select a pruned issue again when it comes back', () => {
        const { result, rerender } = setup();
        act(() => result.current.toggle(2, true));

        rerender({ ids: [1, 3], filtersKey: 'status=unresolved' });
        rerender({ ids: [1, 2, 3], filtersKey: 'status=unresolved' });

        expect(result.current.selected.size).toBe(0);
    });

    it('clears the selection when a filter changes', () => {
        const { result, rerender } = setup();
        act(() => result.current.toggleAll(true));

        // The old rows stay while the new list loads.
        rerender({ ids: [1, 2, 3], filtersKey: 'status=resolved' });

        expect(result.current.selected.size).toBe(0);
    });

    it('keeps the same set when nothing changes', () => {
        const { result, rerender } = setup();
        act(() => result.current.toggle(1, true));
        const before = result.current.selected;

        rerender({ ids: [1, 2, 3], filtersKey: 'status=unresolved' });

        expect(result.current.selected).toBe(before);
    });
});
