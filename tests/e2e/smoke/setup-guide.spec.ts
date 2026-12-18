import { expect, test, type Route } from '@playwright/test';

import {
    checkEveryViewport,
    createProject,
    deleteProject,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
    type E2eProject,
} from '../fixtures';

async function isFirstEventPoll(route: Route): Promise<boolean> {
    const only = await route.request().headerValue('x-inertia-partial-data');

    return only?.split(',').includes('firstEvent') ?? false;
}

test.describe('setup guide', () => {
    /** The project that a test creates. afterEach deletes it (B-037). */
    let created: E2eProject | undefined;

    test.afterEach(async ({ page }) => {
        if (created) {
            await deleteProject(page, created);
            created = undefined;
        }
    });

    test('shows the first event, the connection details and the snippets', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        const project = projects.find((item) => item.name === 'Storefront');
        expect(project).toBeDefined();

        await logInOnce(page, users.owner);
        await page.goto(`/projects/${project?.id}/first-event`);

        await expect(
            page.getByRole('heading', {
                level: 1,
                name: `Send the first event to ${project?.name}`,
            }),
        ).toBeVisible();
        await expect(page).toHaveTitle(
            `Send the first event to ${project?.name} - rustybar`,
        );

        const main = page.getByRole('main');
        const status = main
            .getByRole('status')
            .filter({ hasText: 'First event received' });
        await expect(status).toBeVisible();
        // QA-ux-6: the time of the first event uses Time.
        await expect(status.locator('time')).toHaveAttribute('datetime', /Z$/);
        await expect(
            main.getByRole('link', { name: 'Open the issue' }),
        ).toHaveAttribute(
            'href',
            new RegExp(`/projects/${project?.id}/issues/\\d+$`),
        );

        // The rustybar values come first. The server key never shows here.
        await expect(
            main.getByRole('button', { name: 'Copy the rustybar URL' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Copy the rustybar browser key' }),
        ).toBeVisible();
        await expect(
            main.getByRole('link', { name: 'keys page' }).first(),
        ).toHaveAttribute('href', new RegExp(`/projects/${project?.id}/keys$`));

        // The Sentry and Rollbar values are in a section that is closed at
        // first.
        await expect(
            main.getByRole('button', { name: 'Copy the Sentry DSN' }),
        ).toHaveCount(0);
        const legacyValues = main.getByRole('button', {
            name: 'Show the Sentry and Rollbar values',
        });
        await expect(legacyValues).toHaveAttribute('aria-expanded', 'false');
        await legacyValues.click();
        await expect(
            main.getByRole('button', {
                name: 'Hide the Sentry and Rollbar values',
            }),
        ).toHaveAttribute('aria-expanded', 'true');
        await expect(
            main.getByRole('button', { name: 'Copy the Sentry DSN' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', {
                name: 'Copy the Rollbar browser token',
            }),
        ).toBeVisible();

        // QA-a11y-5: the test command takes keyboard focus, so a keyboard
        // can scroll it.
        const command = main.getByRole('group', { name: 'Test command' });
        await command.focus();
        await expect(command).toBeFocused();
        await expect(command).toContainText('/api/ingest/v1/batch');
        await expect(command).toContainText('Bearer rbs_...');

        // The rustybar platforms use the tablist pattern.
        const platforms = main.getByRole('tablist', {
            name: 'rustybar SDKs platform',
        });
        const laravel = platforms.getByRole('tab', { name: 'Laravel' });
        await expect(laravel).toHaveAttribute('aria-selected', 'true');
        await laravel.focus();
        await page.keyboard.press('ArrowRight');
        await expect(
            platforms.getByRole('tab', { name: 'PHP' }),
        ).toHaveAttribute('aria-selected', 'true');

        // The legacy SDKs are closed at first.
        await expect(
            main.getByRole('tablist', { name: 'SDK family' }),
        ).toHaveCount(0);
        await main
            .getByRole('button', { name: 'Show the legacy SDKs' })
            .click();
        const families = main.getByRole('tablist', { name: 'SDK family' });
        const sentry = families.getByRole('tab', { name: 'Sentry SDK' });
        await expect(sentry).toHaveAttribute('aria-selected', 'true');
        await sentry.focus();
        await page.keyboard.press('ArrowRight');
        const rollbar = families.getByRole('tab', { name: 'Rollbar SDK' });
        await expect(rollbar).toHaveAttribute('aria-selected', 'true');

        // The server snippets show a placeholder, never the server token.
        await main
            .getByRole('tablist', { name: 'Rollbar SDK platform' })
            .getByRole('tab', { name: 'PHP' })
            .click();
        await expect(
            main.getByText(/<post_server_item token>/).first(),
        ).toBeVisible();

        await checkEveryViewport(page, 'setup-guide');

        // The code scrolls inside its block at 360 px. checkEveryViewport
        // ends at 1280 px, so set the width here.
        await page.setViewportSize({ width: 360, height: 800 });
        const overflow = await command.evaluate(
            (element) => element.scrollWidth > element.clientWidth,
        );
        expect(overflow).toBe(true);
    });

    test('waits live, pauses after a failed poll, then shows the first event', async ({
        page,
    }) => {
        // The test creates and deletes a project, and scans four viewports
        // while the page polls. That takes longer than the default timeout.
        test.slow();
        const { users, projects, issues } = fixtures();
        const storefront = projects.find((item) => item.name === 'Storefront');
        const name = `Setup guide e2e ${Date.now()}`;

        await page.addInitScript(() => {
            // The test hook of hooks/use-live-poll.ts: poll every 300 ms.
            (
                window as Window & { __MOTHTRAP_LIVE_POLL_MS__?: number }
            ).__MOTHTRAP_LIVE_POLL_MS__ = 300;
        });
        await logInOnce(page, users.owner);
        created = await createProject(page, name, 'php');
        const id = created.id;

        let mode: 'pass' | 'fail' | 'event' = 'pass';
        let polls = 0;
        await page.route(`**/projects/${id}/first-event*`, async (route) => {
            if (!(await isFirstEventPoll(route))) {
                await route.continue();

                return;
            }

            polls++;

            if (mode === 'fail') {
                await route.fulfill({
                    status: 500,
                    body: 'Server error',
                });

                return;
            }

            const response = await route.fetch();
            const body = await response.json();

            // The smoke runs no ingest service. The poll answer
            // gets the first event that the ingest writes for the
            // test command.
            if (mode === 'event') {
                body.props.firstEvent = {
                    issue_id: issues.systemFrames,
                    issue_url: `/projects/${storefront?.id}/issues/${issues.systemFrames}`,
                    title: 'RuntimeException: rustybar test event',
                    received_at: new Date().toISOString(),
                };
            }

            await route.fulfill({ response, json: body });
        });

        await page.goto(`/projects/${id}/first-event`);
        const main = page.getByRole('main');
        await expect(page.getByRole('heading', { level: 1 })).toContainText(
            name,
        );

        const status = main
            .getByRole('status')
            .filter({ hasText: /first event|live updates/i });
        await expect(status).toContainText('Waiting for the first event');
        await expect.poll(() => polls).toBeGreaterThan(1);
        await checkEveryViewport(page, 'setup-guide-waiting');

        mode = 'fail';
        await expect(status).toContainText('Live updates paused.');
        await expectNoAxeViolations(page);

        mode = 'event';
        await main.getByRole('button', { name: 'Resume updates' }).click();
        await expect(status).toContainText('First event received');
        await expect(status).toContainText(
            'RuntimeException: rustybar test event',
        );

        await main.getByRole('link', { name: 'Open the issue' }).click();
        await expect(page).toHaveURL(
            new RegExp(`/issues/${issues.systemFrames}$`),
        );
    });

    test('Create browser token sends one request and shows the token', async ({
        page,
    }) => {
        const name = `Setup guide token e2e ${Date.now()}`;

        await logInOnce(page, fixtures().users.owner);
        created = await createProject(page, name, 'php');
        const id = created.id;

        // A new project gets rustybar keys and no Rollbar browser token.
        await page.goto(`/projects/${id}/first-event`);

        const main = page.getByRole('main');
        await expect(
            main.getByRole('button', { name: 'Copy the rustybar browser key' }),
        ).toBeVisible();
        await main
            .getByRole('button', { name: 'Show the Sentry and Rollbar values' })
            .click();
        // A new project has no Sentry key. The page says so in the closed
        // section, not as a fault at the top.
        await expect(
            main.getByText('This project has no Sentry key.'),
        ).toBeVisible();
        await expect(
            main.getByText('This project has no browser token.'),
        ).toBeVisible();
        await expect(
            main.getByRole('button', {
                name: 'Copy the Rollbar browser token',
            }),
        ).toHaveCount(0);
        await expectNoAxeViolations(page);

        let creates = 0;
        page.on('request', (request) => {
            if (
                request.method() === 'POST' &&
                request.url().endsWith(`/projects/${id}/keys`)
            ) {
                creates++;
            }
        });

        await main
            .getByRole('button', { name: 'Create browser token' })
            .dblclick();
        await expect(
            main.getByRole('button', {
                name: 'Copy the Rollbar browser token',
            }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Create browser token' }),
        ).toHaveCount(0);
        expect(creates).toBe(1);
    });
});
