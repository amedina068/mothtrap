import { useEffect, useRef, useState, type RefObject } from 'react';

import { selectIssueId } from '@/components/issues/list/IssueTable';
import { focusAfterToast } from '@/lib/focus';

/** The changed ids, and the ids of the page in its order before the change. */
type ChangedRows = { ids: number[]; order: number[] };

/**
 * Where the focus goes after the next list of a bulk change. After the
 * change, the next row gets it when the changed rows left the page. After
 * an Undo, the first changed row gets it.
 */
type FocusRequest = ChangedRows & { after: 'change' | 'undo' };

/**
 * The row after the changed rows, else the row before them, else the first
 * row of the new list, else null.
 */
export function nextRowId(
    { ids: changedIds, order }: ChangedRows,
    ids: readonly number[],
): number | null {
    const changed = new Set(changedIds);
    const start = order.findIndex((id) => changed.has(id));
    const kept = (id: number) => !changed.has(id) && ids.includes(id);

    return (
        order.slice(start).find(kept) ??
        order.slice(0, start).reverse().find(kept) ??
        ids[0] ??
        null
    );
}

/**
 * Moves the focus after a bulk change and after its Undo. Give the rows
 * of the page and the element that gets the focus when no row is left.
 * `onChanged` runs when the change lands. Its list can show in the same
 * render or before it, so a counter runs the effect again.
 */
export function useBulkFocus(
    rows: readonly { id: number }[],
    fallback: RefObject<HTMLElement | null>,
) {
    const request = useRef<FocusRequest | null>(null);
    const [changesLanded, setChangesLanded] = useState(0);

    useEffect(() => {
        const current = request.current;

        if (current === null) {
            return;
        }

        request.current = null;
        const ids = rows.map((row) => row.id);
        const restored = current.after === 'undo';

        // After a change, the focus stays in the bulk bar if the rows stay.
        if (!restored && current.ids.some((id) => ids.includes(id))) {
            return;
        }

        const target = restored
            ? (current.ids.find((id) => ids.includes(id)) ?? null)
            : nextRowId(current, ids);
        const row =
            target === null
                ? null
                : document.getElementById(selectIssueId(target));

        focusAfterToast(row ?? fallback.current);
    }, [rows, changesLanded, fallback]);

    const order = rows.map((row) => row.id);

    return {
        onChanged: (ids: number[]) => {
            request.current = { ids, order, after: 'change' };
            setChangesLanded((count) => count + 1);
        },
        onUndo: (ids: number[]) => {
            request.current = { ids, order, after: 'undo' };
        },
    };
}
