import path from 'node:path';

import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

/**
 * Unit tests for hooks and logic. vite.config.ts is not used here, because
 * its Laravel plugin needs the Vite manifest setup. Do not write snapshot tests of
 * markup. Assert the behavior instead.
 */
export default defineConfig({
    plugins: [react()],
    resolve: {
        alias: {
            '@': path.resolve(import.meta.dirname, 'resources/js'),
        },
    },
    test: {
        environment: 'jsdom',
        include: ['resources/js/**/*.test.{ts,tsx}', 'scripts/**/*.test.mjs'],
        setupFiles: ['resources/js/test/setup.ts'],
    },
});
