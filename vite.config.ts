import inertia from '@inertiajs/vite';
import { wayfinder } from '@laravel/vite-plugin-wayfinder';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { bunny } from 'laravel-vite-plugin/fonts';
import { defineConfig, type Rolldown } from 'vite';

/**
 * The roots of the shell: the layout, the sidebar, and the Radix and
 * Floating UI packages of its menus, sheet and tooltips. A rule on the
 * importers cannot find these packages, because the `radix-ui` package
 * imports all of them, and the login page imports `radix-ui` too.
 */
const SHELL_ROOTS = new RegExp(
    [
        'resources/js/layouts/AppLayout\\.tsx',
        'resources/js/components/app/',
        'resources/js/components/ui/(sidebar|sheet|tooltip|dropdown-menu)\\.tsx',
        'node_modules/@radix-ui/react-(dropdown-menu|menu|dialog|tooltip|popper|arrow|focus-scope|focus-guards|dismissable-layer|portal|roving-focus|collection|direction)/',
        'node_modules/@floating-ui/',
        'node_modules/(aria-hidden|react-remove-scroll|react-remove-scroll-bar|react-style-singleton|use-sidecar|use-callback-ref|get-nonce|detect-node-es)/',
    ].join('|'),
);

/**
 * Puts the app shell in one `shell` chunk: the layout, the sidebar, and
 * each module that only the shell imports (Radix menus, the sheet, the
 * nav helpers and their icons). A module that a page or the login page
 * also imports stays out, so the login page does not load the shell.
 */
function shellChunk(
    id: string,
    ctx: { getModuleInfo(id: string): Rolldown.ModuleInfo | null },
): string | null {
    const memo = new Map<string, boolean>();

    const inShell = (moduleId: string): boolean => {
        const known = memo.get(moduleId);

        if (known !== undefined) {
            return known;
        }

        // An import cycle counts as "not in the shell".
        memo.set(moduleId, false);
        const info = ctx.getModuleInfo(moduleId);
        const result =
            SHELL_ROOTS.test(moduleId) ||
            (!!info &&
                !info.isEntry &&
                info.dynamicImporters.length === 0 &&
                info.importers.length > 0 &&
                info.importers.every(inShell));
        memo.set(moduleId, result);

        return result;
    };

    return inShell(id) ? 'shell' : null;
}

export default defineConfig({
    plugins: [
        laravel({
            input: ['resources/css/app.css', 'resources/js/app.tsx'],
            refresh: true,
            fonts: [
                bunny('Instrument Sans', {
                    weights: [400, 500, 600],
                }),
            ],
        }),
        // SSR stays off. The dashboard is behind a login, so SSR adds no value.
        inertia({ ssr: false }),
        tailwindcss(),
        react(),
        wayfinder({
            formVariants: true,
        }),
    ],
    build: {
        rolldownOptions: {
            output: {
                // The app shell (the layout, the sidebar and the Radix code
                // that only they use) is one chunk that every signed-in page
                // shares. A page chunk then holds only its own page.
                codeSplitting: {
                    groups: [
                        {
                            name: shellChunk,
                            includeDependenciesRecursively: false,
                        },
                    ],
                },
            },
        },
    },
    server: {
        watch: {
            ignored: ['**/.claude/**', '**/vendor/**', '**/ingest/**'],
        },
    },
});
