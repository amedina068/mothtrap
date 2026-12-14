/**
 * Moves the focus to `element` after a toast action, for example Undo.
 * When the focus leaves the toaster, Sonner focuses the element of the
 * time before the toast. So the toast button loses the focus first, Sonner
 * moves it back, and then `element` gets it (BUGS.md B-058).
 */
export function focusAfterToast(element: HTMLElement | null): void {
    if (element === null) {
        return;
    }

    const active = document.activeElement;

    if (
        active instanceof HTMLElement &&
        active.closest('[data-sonner-toaster]')
    ) {
        active.blur();
    }

    element.focus();
}
