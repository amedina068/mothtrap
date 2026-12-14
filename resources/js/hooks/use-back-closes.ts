import { router } from '@inertiajs/react';
import { useEffect, useEffectEvent } from 'react';

// The listener that reloads the page after a dialog closed. A new dialog
// removes it, so only one is active.
let reloadOnReturn: (() => void) | null = null;

function stopReloadOnReturn(): void {
    if (reloadOnReturn !== null) {
        window.removeEventListener('popstate', reloadOnReturn);
        reloadOnReturn = null;
    }
}

/**
 * After the dialog closes, the entry of the dialog is ahead in the history
 * with an old copy of the page. If the next popstate stays on the same
 * URL, Forward went to that entry, so the page loads its props again.
 */
function reloadOnNextReturn(href: string): void {
    stopReloadOnReturn();
    reloadOnReturn = () => {
        stopReloadOnReturn();

        // A reload of Inertia v3 always keeps the scroll position.
        if (window.location.href === href) {
            router.reload();
        }
    };
    window.addEventListener('popstate', reloadOnReturn);
}

/**
 * The Back button of the browser closes a dialog, and the page stays.
 *
 * When the dialog opens, the hook moves the history entry of the page up
 * one place and leaves an entry with a null state below it. Inertia gets
 * the popstate event first, and for a null state it keeps the current page
 * and scrolls to the top. The hook then gives the entry its Inertia state
 * again and restores the scroll position. When the dialog closes in a
 * different way, the hook goes back to that entry itself.
 *
 * An extra entry with the same URL stays in two cases: a reload while the
 * dialog is open, and a visit to a different page from the open dialog.
 * Back then stays on the page one time.
 */
export function useBackCloses(open: boolean, onBack: () => void): void {
    const close = useEffectEvent(onBack);

    useEffect(() => {
        if (!open) {
            return;
        }

        stopReloadOnReturn();

        const href = window.location.href;
        const scroll = { x: window.scrollX, y: window.scrollY };
        let latest: unknown = window.history.state;
        let entryOnTop = true;
        window.history.replaceState(null, '', href);
        window.history.pushState(latest, '', href);

        function restore(): void {
            window.history.replaceState(latest, '', href);
            window.scrollTo(scroll.x, scroll.y);
            reloadOnNextReturn(href);
        }

        function onPopState(): void {
            entryOnTop = false;
            restore();
            close();
        }

        window.addEventListener('popstate', onPopState, { once: true });

        return () => {
            window.removeEventListener('popstate', onPopState);

            if (!entryOnTop) {
                return;
            }

            // The timeout lets Inertia write a saved page into the entry
            // first. The entry below then gets that newer page.
            window.setTimeout(() => {
                // A link in the dialog went to a different page.
                if (window.location.href !== href) {
                    return;
                }

                latest = window.history.state;
                window.addEventListener('popstate', restore, { once: true });
                window.history.back();
            });
        };
    }, [open]);
}
