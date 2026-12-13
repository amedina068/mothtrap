import path from 'node:path';

import { defineConfig, devices } from '@playwright/test';

/**
 * The e2e smoke. `npm run smoke` builds the frontend, then this config
 * starts `php artisan serve` on a database that only the smoke uses.
 * `tests/e2e/seed.php` deletes and seeds that database first.
 *
 * The default database is SQLite in `tests/e2e/.state`. CI uses Postgres:
 * set E2E_DB_CONNECTION=pgsql and the E2E_DB_* values to do the same.
 * Set E2E_CHROMIUM_PATH to use a system Chromium in place of the browser
 * that `npx playwright install chromium` downloads.
 */
const port = Number(process.env.E2E_PORT ?? 8765);
const baseURL = `http://127.0.0.1:${port}`;
const connection = process.env.E2E_DB_CONNECTION ?? 'sqlite';

const database: Record<string, string> =
    connection === 'sqlite'
        ? {
              DB_CONNECTION: 'sqlite',
              DB_DATABASE: path.resolve('tests/e2e/.state/e2e.sqlite'),
          }
        : {
              DB_CONNECTION: connection,
              DB_HOST: process.env.E2E_DB_HOST ?? '127.0.0.1',
              DB_PORT: process.env.E2E_DB_PORT ?? '5432',
              DB_DATABASE: process.env.E2E_DB_DATABASE ?? 'rustybar_e2e',
              DB_USERNAME: process.env.E2E_DB_USERNAME ?? 'postgres',
              DB_PASSWORD: process.env.E2E_DB_PASSWORD ?? 'postgres',
          };

export default defineConfig({
    testDir: 'tests/e2e',
    outputDir: 'test-results/e2e',
    fullyParallel: false,
    forbidOnly: !!process.env.CI,
    retries: process.env.CI ? 1 : 0,
    workers: 1,
    reporter: process.env.CI ? [['github'], ['list']] : 'list',
    use: {
        baseURL,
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
    webServer: {
        command: `php tests/e2e/seed.php && php artisan serve --no-reload --host=127.0.0.1 --port=${port}`,
        url: `${baseURL}/up`,
        reuseExistingServer: false,
        timeout: 120_000,
        stdout: 'ignore',
        stderr: 'pipe',
        env: {
            ...database,
            RUSTYBAR_E2E: '1',
            APP_URL: baseURL,
        },
    },
});
