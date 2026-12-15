import '../css/app.css';

import { createInertiaApp } from '@inertiajs/react';
import type { ComponentType } from 'react';

import { Toaster } from '@/components/ui/sonner';
import { initializeFlashToast, TOASTER_OFFSETS } from '@/lib/flashToast';
import { registerHttpErrors } from '@/lib/http-errors';
import { initializeTheme, resolveAppearance } from '@/lib/theme';

// The product name, not APP_NAME: a build with an old `.env` must not
// show "Laravel" in the title.
const appName = 'rustybar';

// A test file is not a page. Page tests live in test/pages, and this
// pattern keeps a test out of the build if one lands in pages.
const pages = import.meta.glob<{ default: ComponentType }>([
    './pages/**/*.tsx',
    '!./pages/**/*.test.tsx',
]);

const notReadyTitle = 'This page is not ready yet';
const notReadyText = 'The new version of this page is in progress.';

/**
 * Track B ports the Vue pages to React one slice at a time. Until B9, a page
 * without a React file shows this text, not a blank page. A signed-in page
 * shows it in the shell, so the nav still works.
 */
function PageNotPorted() {
    return (
        <main className="mx-auto flex min-h-svh max-w-md flex-col justify-center gap-2 p-6">
            <h1 className="text-xl font-semibold">{notReadyTitle}</h1>
            <p className="text-sm text-muted-foreground">{notReadyText}</p>
        </main>
    );
}

// One component for each page name. A partial reload (for example the
// deferred props of the issue list) resolves the page again. A new component
// type would remount the page and lose the keyboard focus.
const notPortedPages = new Map<string, Promise<ComponentType>>();

function notPorted(name: string): Promise<ComponentType> {
    let page = notPortedPages.get(name);

    if (!page) {
        page = makeNotPorted(name);
        notPortedPages.set(name, page);
    }

    return page;
}

async function makeNotPorted(name: string): Promise<ComponentType> {
    if (name.startsWith('auth/')) {
        return PageNotPorted;
    }

    if (name.startsWith('settings/')) {
        const { default: SettingsLayout } =
            await import('./layouts/SettingsLayout');

        // The page owns its h1: "settings/Profile" shows "Profile".
        const title = name.slice('settings/'.length);

        return function SettingsPageNotPorted() {
            return (
                <SettingsLayout>
                    <h1 className="text-xl font-semibold">{title}</h1>
                    <p className="mt-2 text-sm text-muted-foreground">
                        {notReadyText}
                    </p>
                </SettingsLayout>
            );
        };
    }

    const { default: AppLayout } = await import('./layouts/AppLayout');

    return function AppPageNotPorted() {
        return (
            <AppLayout>
                <h1 className="text-xl font-semibold">{notReadyTitle}</h1>
                <p className="mt-2 text-sm text-muted-foreground">
                    {notReadyText}
                </p>
            </AppLayout>
        );
    };
}

initializeTheme();
initializeFlashToast();
registerHttpErrors();

void createInertiaApp({
    title: (title) => (title ? `${title} - ${appName}` : appName),
    resolve: async (name) => {
        const page = pages[`./pages/${name}.tsx`];

        return page ? (await page()).default : notPorted(name);
    },
    withApp: (app) => (
        <>
            {app}
            <Toaster theme={resolveAppearance()} {...TOASTER_OFFSETS} />
        </>
    ),
    strictMode: true,
    progress: {
        color: 'var(--primary)',
    },
});
