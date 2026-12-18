import { defineConfig, devices } from '@playwright/test';

import { binary, servers } from './tests/e2e/servers';

/**
 * The e2e smoke. `npm run smoke` builds the frontend, then this config
 * starts the app binary two times, each on a database that only the smoke
 * uses (see tests/e2e/servers.ts). `rustybar e2e:seed` deletes and seeds
 * the main database first. `rustybar e2e:first-run fresh` makes the empty
 * database of the first-run journey. Both commands are hidden and refuse
 * to run without MOTHTRAP_E2E=1.
 *
 * Set E2E_BINARY to the binary to test. The default is
 * target/debug/mothtrap, so run `cargo build` first.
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
            command: `${binary} e2e:seed && exec ${binary}`,
            url: `${main.url}/up`,
            reuseExistingServer: false,
            timeout: 120_000,
            stdout: 'ignore',
            stderr: 'pipe',
            env: main.env,
        },
        {
            command: `${binary} e2e:first-run fresh && exec ${binary}`,
            url: `${firstRun.url}/up`,
            reuseExistingServer: false,
            timeout: 120_000,
            stdout: 'ignore',
            stderr: 'pipe',
            env: firstRun.env,
        },
    ],
});
