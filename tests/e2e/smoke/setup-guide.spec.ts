import { expect, test, type Page, type Route } from '@playwright/test';

import {
    checkEveryViewport,
    createProject,
    deleteProject,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
    pageProps,
    sendJson,
    type E2eProject,
} from '../fixtures';

type ProjectKeyProp = { id: number; scope: string | null };

/** Turns off the browser token that a new project gets. */
async function disableBrowserToken(
    page: Page,
    project: E2eProject,
): Promise<void> {
    await page.goto(`/projects/${project.id}/keys`);
    const { keys } = await pageProps<{ keys: ProjectKeyProp[] }>(page);
    const browserToken = keys.find((key) => key.scope === 'post_client_item');
    expect(browserToken).toBeDefined();

    const response = await sendJson(
        page,
        'PATCH',
        `/projects/${project.id}/keys/${browserToken?.id}`,
        { is_active: false },
    );
    expect(response.status()).toBe(302);
}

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

        await expect(
            main.getByRole('button', { name: 'Copy the Sentry DSN' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', {
                name: 'Copy the Rollbar browser token',
            }),
        ).toBeVisible();
        await expect(
            main.getByRole('link', { name: 'keys page' }),
        ).toHaveAttribute('href', new RegExp(`/projects/${project?.id}/keys$`));

        // QA-a11y-5: the test command takes keyboard focus, so a keyboard
        // can scroll it.
        const command = main.getByRole('group', { name: 'Test command' });
        await command.focus();
        await expect(command).toBeFocused();
        await expect(command).toContainText(`/api/${project?.id}/envelope/`);

        // The SDK tabs use the tablist pattern.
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
            main.getByRole('tabpanel').getByText(/<post_server_item token>/),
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
            // The test hook of hooks/useLivePoll.ts: poll every 300 ms.
            (
                window as Window & { __RUSTYBAR_LIVE_POLL_MS__?: number }
            ).__RUSTYBAR_LIVE_POLL_MS__ = 300;
        });
        await logInOnce(page, users.owner);
        await page.goto('/projects');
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
        await page.goto('/projects');
        created = await createProject(page, name, 'php');
        const id = created.id;

        await disableBrowserToken(page, created);
        await page.goto(`/projects/${id}/first-event`);

        const main = page.getByRole('main');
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
