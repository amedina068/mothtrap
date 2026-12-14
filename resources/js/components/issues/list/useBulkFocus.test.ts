import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';

import { selectIssueId } from '@/components/issues/list/IssueTable';
import { nextRowId, useBulkFocus } from '@/components/issues/list/useBulkFocus';

describe('nextRowId', () => {
    it.each([
        ['the next row', [1, 2, 3, 4], [2, 3], [1, 4], 4],
        ['else the previous row', [1, 2, 3], [2, 3], [1], 1],
        ['else the first row of the new list', [1, 2], [1, 2], [5, 6], 5],
        ['else null', [1, 2], [1, 2], [], null],
    ])('gives %s', (_, order, changed, now, expected) => {
        expect(nextRowId({ ids: changed, order }, now)).toBe(expected);
    });
});

function rows(ids: number[]) {
    for (const id of ids) {
        const box = document.createElement('button');
        box.id = selectIssueId(id);
        document.body.append(box);
    }

    return ids.map((id) => ({ id }));
}

describe('useBulkFocus', () => {
    afterEach(() => document.body.replaceChildren());

    function setup(first: { id: number }[]) {
        const heading = document.createElement('h1');
        heading.tabIndex = -1;
        document.body.append(heading);

        return {
            heading,
            ...renderHook(
                ({ list }) => useBulkFocus(list, { current: heading }),
                {
                    initialProps: { list: first },
                },
            ),
        };
    }

    it('focuses the next row after a change removes the rows', () => {
        const { result, rerender } = setup(rows([1, 2, 3]));

        document.getElementById(selectIssueId(2))?.remove();
        // Inertia sets the new page, then calls onSuccess, in one render.
        act(() => {
            result.current.onChanged([2]);
            rerender({ list: [{ id: 1 }, { id: 3 }] });
        });

        expect(document.activeElement?.id).toBe(selectIssueId(3));
    });

    it('keeps the focus when the changed rows stay', () => {
        const { result, rerender } = setup(rows([1, 2]));

        act(() => {
            result.current.onChanged([2]);
            rerender({ list: [{ id: 1 }, { id: 2 }] });
        });

        expect(document.activeElement).toBe(document.body);
    });

    it('focuses the first restored row after an Undo, on the next list', () => {
        const { result, rerender } = setup(rows([1]));

        result.current.onUndo([2, 3]);
        rows([2, 3]);
        rerender({ list: [{ id: 1 }, { id: 2 }, { id: 3 }] });

        expect(document.activeElement?.id).toBe(selectIssueId(2));
    });

    it('focuses the heading when the list is empty', () => {
        const { heading, result, rerender } = setup(rows([1]));

        act(() => {
            result.current.onChanged([1]);
            rerender({ list: [] });
        });

        expect(document.activeElement).toBe(heading);
    });
});
