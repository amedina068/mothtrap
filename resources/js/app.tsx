import { createInertiaApp } from '@inertiajs/react';
import type { ComponentType } from 'react';

import { Toaster } from '@/components/ui/sonner';
import { initializeFlashToast } from '@/lib/flashToast';
import { registerHttpErrors } from '@/lib/http-errors';
import { initializeTheme, resolveAppearance } from '@/lib/theme';

const appName = import.meta.env.VITE_APP_NAME || 'rustybar';

const pages = import.meta.glob<{ default: ComponentType }>('./pages/**/*.tsx');

/**
 * Track B ports the Vue pages to React one slice at a time. Until B9, a page
 * without a React file shows this text, not a blank page.
 */
function PageNotPorted() {
    return (
        <main className="mx-auto flex min-h-svh max-w-md flex-col justify-center gap-2 p-6">
            <h1 className="text-xl font-semibold">
                This page is not ready yet
            </h1>
            <p className="text-sm text-muted-foreground">
                The new version of this page is in progress.
            </p>
        </main>
    );
}

initializeTheme();
initializeFlashToast();
registerHttpErrors();

void createInertiaApp({
    title: (title) => (title ? `${title} - ${appName}` : appName),
    resolve: async (name) => {
        const page = pages[`./pages/${name}.tsx`];

        return page ? (await page()).default : PageNotPorted;
    },
    withApp: (app) => (
        <>
            {app}
            <Toaster theme={resolveAppearance()} />
        </>
    ),
    strictMode: true,
    progress: {
        color: 'var(--primary)',
    },
});
