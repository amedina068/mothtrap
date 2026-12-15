import inertia from '@inertiajs/vite';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { bunny } from 'laravel-vite-plugin/fonts';
import { defineConfig } from 'vite';

export default defineConfig({
    plugins: [
        laravel({
            // app.tsx imports app.css. The root view resources/views/app.html
            // loads this one entry, as in the Laravel for Rust starter.
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            // The Rust server uses HTTP by default.
            detectTls: false,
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
    ],
    // Rolldown splits the chunks without a manual group. A manual `shell`
    // group gave a chunk cycle: the shell imported icons from the Projects
    // chunk before that chunk ran, so the sidebar rendered undefined icons.
    // Rolldown moves the shell to a shared chunk when two pages use it.
    server: {
        watch: {
            // The app writes to storage/ and Cargo to target/: neither is a
            // change to the frontend.
            ignored: [
                '**/.claude/**',
                '**/ingest/**',
                '**/storage/**',
                '**/target/**',
            ],
        },
    },
});
