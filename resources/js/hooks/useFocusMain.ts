import { usePage } from '@inertiajs/react';
import { useEffect } from 'react';

/** The id of the main landmark. The skip link points to it. */
export const MAIN_ID = 'main-content';

// The path of the last page that the shell showed. It is outside the hook,
// because each page mounts its own layout.
let shownPath: string | null = null;

/**
 * After a navigation to a new path, moves the focus to the h1 of the main
 * landmark, or to the landmark when the page has no h1. The first page load,
 * a poll and a filter change keep the path, so they keep the focus.
 */
export function useFocusMain(): void {
    const path = usePage().url.split(/[?#]/)[0];

    useEffect(() => {
        const previous = shownPath;
        shownPath = path;

        if (previous === null || previous === path) {
            return;
        }

        const main = document.getElementById(MAIN_ID);
        const target = main?.querySelector('h1') ?? main;

        if (target && !target.hasAttribute('tabindex')) {
            target.setAttribute('tabindex', '-1');
        }

        target?.focus();
    }, [path]);
}
