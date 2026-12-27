import { usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import { MAIN_ID } from '@/lib/nav';

// The path of the last page that the shell showed. It is outside the hook,
// because each page mounts its own layout.
let shownPath: string | null = null;

/**
 * After a navigation to a new path, moves the focus to the h1 of the main
 * landmark, or to the landmark when the page has no h1. A link to a section
 * or a field, for example `/projects/1/settings#repository-heading`, moves it
 * to that element. The first page load, a poll and a filter change keep the path, so
 * they keep the focus.
 */
export function useFocusMain(): void {
    const { url } = usePage();
    const path = url.split(/[?#]/)[0];
    const section = url.split('#')[1];

    useEffect(() => {
        const previous = shownPath;
        shownPath = path;

        if (previous === null || previous === path) {
            return;
        }

        const main = document.getElementById(MAIN_ID);
        const linked = section ? document.getElementById(section) : null;
        const target =
            linked && main?.contains(linked)
                ? linked
                : (main?.querySelector('h1') ?? main);

        // A field is already focusable, and must stay in the Tab order.
        if (target instanceof HTMLElement && target.tabIndex < 0) {
            target.setAttribute('tabindex', '-1');
        }

        target?.focus();
    }, [path, section]);
}
