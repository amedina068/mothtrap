import { useState } from 'react';

const NONE: ReadonlySet<number> = new Set();

type SelectionState = { filtersKey: string; selected: ReadonlySet<number> };

/** The selected ids that are on the page. The same set if none left. */
function pruned(
    selected: ReadonlySet<number>,
    ids: readonly number[],
): ReadonlySet<number> {
    const kept = ids.filter((id) => selected.has(id));

    return kept.length === selected.size ? selected : new Set(kept);
}

/**
 * The selected issues of one list page, as a set of ids. After a reload,
 * the ids that are not on the page leave the set, so an issue that comes
 * back is not selected. A change of `filtersKey` clears the set at once,
 * also while the old rows still show.
 */
export function useIssueSelection(ids: readonly number[], filtersKey: string) {
    const [state, setState] = useState<SelectionState>({
        filtersKey,
        selected: NONE,
    });
    const selected = pruned(
        state.filtersKey === filtersKey ? state.selected : NONE,
        ids,
    );

    // Store the pruned set during the render, not in an effect, so no
    // render shows an id that left the page.
    if (state.filtersKey !== filtersKey || state.selected !== selected) {
        setState({ filtersKey, selected });
    }

    const select = (next: Iterable<number>) =>
        setState({ filtersKey, selected: new Set(next) });

    return {
        selected,
        toggle: (id: number, on: boolean) =>
            select(
                on
                    ? [...selected, id]
                    : [...selected].filter((item) => item !== id),
            ),
        toggleAll: (on: boolean) => select(on ? ids : []),
    };
}
