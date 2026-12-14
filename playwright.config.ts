import { defineConfig, devices } from '@playwright/test';

import { servers } from './tests/e2e/servers';

/**
 * The e2e smoke. `npm run smoke` builds the frontend, then this config
 * starts `php artisan serve` two times, each on a database that only the
 * smoke uses (see tests/e2e/servers.ts). `tests/e2e/seed.php` deletes and
 * seeds the main database first. `tests/e2e/first-run.php fresh` makes the
 * empty database of the first-run journey.
 *
 * Set E2E_CHROMIUM_PATH to use a system Chromium in place of the browser
 * that `npx playwright install chromium` downloads.
 */
const { main, firstRun } = servers;

export default defineConfig({
    testDir: 'tests/e2e',
    outputDir: 'test-results/e2e',
    fullyParallel: false,
    forbidOnly: !!process.env.CI,
    retries: process.env.CI ? 1 : 0,
    workers: 1,
    reporter: process.env.CI ? [['github'], ['list']] : 'list',
    use: {
        baseURL: main.url,
        trace: 'retain-on-failure',
        screenshot: 'only-on-failure',
    },
    projects: [
        {
            name: 'chromium',
            use: {
                ...devices['Desktop Chrome'],
                launchOptions: process.env.E2E_CHROMIUM_PATH
                    ? { executablePath: process.env.E2E_CHROMIUM_PATH }
                    : {},
            },
        },
    ],
    webServer: [
        {
            command: `php tests/e2e/seed.php && php artisan serve --no-reload --host=127.0.0.1 --port=${main.port}`,
            url: `${main.url}/up`,
            reuseExistingServer: false,
            timeout: 120_000,
            stdout: 'ignore',
            stderr: 'pipe',
            env: main.env,
        },
        {
            command: `php tests/e2e/first-run.php fresh && php artisan serve --no-reload --host=127.0.0.1 --port=${firstRun.port}`,
            url: `${firstRun.url}/up`,
            reuseExistingServer: false,
            timeout: 120_000,
            stdout: 'ignore',
            stderr: 'pipe',
            env: firstRun.env,
        },
    ],
});
