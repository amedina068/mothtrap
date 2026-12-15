import { useEffect, useRef } from 'react';

/**
 * One keyboard shortcut. The page shows the same list in its help dialog,
 * and each hotkey also has a visible button that does the same action.
 */
export type Hotkey = {
    /** The `KeyboardEvent.key` value, for example `j` or `?`. */
    key: string;
    /** The help dialog text, for example "Go to the next issue". */
    label: string;
    run: () => void;
};

// A key typed in these elements belongs to them, not to the page.
const TYPING_OR_WIDGET = [
    'input',
    'textarea',
    'select',
    '[contenteditable]:not([contenteditable="false"])',
    '[role="dialog"]',
    '[role="alertdialog"]',
    '[role="menu"]',
    '[role="menubar"]',
    '[role="listbox"]',
    '[role="combobox"]',
].join(', ');

function isSafe(event: KeyboardEvent): boolean {
    if (
        event.defaultPrevented ||
        event.repeat ||
        event.isComposing ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
    ) {
        return false;
    }

    const target = event.target instanceof Element ? event.target : null;

    if (target?.closest(TYPING_OR_WIDGET)) {
        return false;
    }

    // A modal dialog can be open while the focus is outside it.
    return document.querySelector('[aria-modal="true"]') === null;
}

/**
 * Runs page shortcuts while the component is mounted. A shortcut does not
 * run while an input, a dialog or a menu has the focus, while a modal
 * dialog is open, or with Control, Meta or Alt (WCAG 2.1.4).
 */
export function useHotkeys(
    hotkeys: readonly Hotkey[],
    { enabled = true }: { enabled?: boolean } = {},
): void {
    const latest = useRef(hotkeys);

    useEffect(() => {
        latest.current = hotkeys;
    }, [hotkeys]);

    useEffect(() => {
        if (!enabled) {
            return;
        }

        const onKeyDown = (event: KeyboardEvent): void => {
            const hotkey = latest.current.find(
                (item) => item.key === event.key,
            );

            if (hotkey === undefined || !isSafe(event)) {
                return;
            }

            event.preventDefault();
            hotkey.run();
        };

        document.addEventListener('keydown', onKeyDown);

        return () => document.removeEventListener('keydown', onKeyDown);
    }, [enabled]);
}
