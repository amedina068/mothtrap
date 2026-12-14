import type { UrlMethodPair } from '@inertiajs/core';
import type { RefObject } from 'react';
import { useCallback, useState } from 'react';

import { useMutation } from '@/hooks/use-mutation';

/** The props that a thin `ConfirmDialog` wrapper takes from the hook. */
export type ConfirmRemovalState = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    onConfirm: () => void;
    processing: boolean;
};

/** The props of a thin `ConfirmDialog` wrapper for one removal. */
export type ConfirmRemovalDialogProps = ConfirmRemovalState & {
    /**
     * The page h1 with `tabIndex={-1}`. It gets the focus after the removal
     * deletes the row and its button.
     */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/**
 * The state of one "remove a row" confirm on a page: the target and the
 * open state.
 *
 * `ask(row)` opens the dialog. The target stays set after the close, so
 * the title does not change while the dialog animates out. The confirm
 * sends the route with `preserveState`, or Inertia mounts the page again
 * and the heading ref points to an old element (B-035). The dialog closes
 * only on success, so the user can try again after a failure.
 *
 * The page owns the h1 ref and gives it to the dialog as `fallbackFocus`.
 * The hook returns no ref, because the React Compiler lint refuses a read
 * of any field of a hook result that holds a ref during render.
 */
export function useConfirmRemoval<T>(route: (target: T) => UrlMethodPair) {
    const { run, processing } = useMutation();
    const [target, setTarget] = useState<T | null>(null);
    const [open, setOpen] = useState(false);

    const ask = useCallback((next: T) => {
        setTarget(next);
        setOpen(true);
    }, []);

    function confirm(): void {
        if (target === null) {
            return;
        }

        run('remove', route(target), {
            preserveState: true,
            onSuccess: () => setOpen(false),
        });
    }

    const dialog: ConfirmRemovalState = {
        open,
        onOpenChange: setOpen,
        onConfirm: confirm,
        processing: processing('remove'),
    };

    return { target, ask, dialog };
}
