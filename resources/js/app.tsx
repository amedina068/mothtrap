import '../css/app.css';

import { createInertiaApp } from '@inertiajs/react';
import type { ComponentType } from 'react';

import { Toaster } from '@/components/ui/sonner';
import { watchDeferredFailures } from '@/lib/deferred-failures';
import { initializeFlashToast, TOASTER_OFFSETS } from '@/lib/flashToast';
import { registerHttpErrors } from '@/lib/http-errors';
import { reloadStaleHistory, watchIssueList } from '@/lib/issue-history';
import { initializeTheme, resolveAppearance } from '@/lib/theme';

// The product name, not APP_NAME: a build with an old `.env` must not
// show "Laravel" in the title.
const appName = 'Mothtrap';

// A test file is not a page. Page tests live in test/pages, and this
// pattern keeps a test out of the build if one lands in pages.
const pages = import.meta.glob<{ default: ComponentType }>([
    './pages/**/*.tsx',
    '!./pages/**/*.test.tsx',
]);

initializeTheme();
initializeFlashToast();
registerHttpErrors();
watchDeferredFailures();
reloadStaleHistory();
watchIssueList();

void createInertiaApp({
    title: (title) => (title ? `${title} - ${appName}` : appName),
    resolve: async (name) => {
        const page = pages[`./pages/${name}.tsx`];

        if (!page) {
            throw new Error(`The page ${name} does not exist.`);
        }

        return (await page()).default;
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
