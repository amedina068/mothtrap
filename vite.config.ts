import inertia from '@inertiajs/vite';
import { wayfinder } from '@laravel/vite-plugin-wayfinder';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { bunny } from 'laravel-vite-plugin/fonts';
import { defineConfig } from 'vite';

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
    // Rolldown splits the chunks without a manual group. A manual `shell`
    // group gave a chunk cycle: the shell imported icons from the Projects
    // chunk before that chunk ran, so the sidebar rendered undefined icons.
    // Rolldown moves the shell to a shared chunk when two pages use it.
    server: {
        watch: {
            ignored: ['**/.claude/**', '**/vendor/**', '**/ingest/**'],
        },
    },
});
