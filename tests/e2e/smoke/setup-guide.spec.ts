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

    test('shows the first event, the snippets and the connection details', async ({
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
                name: 'Setup guide',
            }),
        ).toBeVisible();
        await expect(page).toHaveTitle(
            `Setup guide - ${project?.name} - Mothtrap`,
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

        // The platforms use the tablist pattern.
        const platforms = main.getByRole('tablist', {
            name: 'What is your app?',
        });
        await platforms.getByRole('tab', { name: 'Laravel' }).click();
        await page.keyboard.press('ArrowRight');
        await expect(
            platforms.getByRole('tab', { name: 'PHP' }),
        ).toHaveAttribute('aria-selected', 'true');

        // The key of the project is gone, so the page offers a new one.
        await expect(main.getByText(/mts_\.\.\./).first()).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Make a new server key' }),
        ).toBeVisible();
        // The placeholder is not a key, so no button copies it.
        await expect(
            main.getByRole('button', { name: 'Copy the code of step 2' }),
        ).toHaveCount(0);
        await checkEveryViewport(page, 'setup-guide');
        await page.setViewportSize({ width: 1280, height: 800 });

        await platforms.getByRole('tab', { name: 'Other' }).click();
        await expect(
            main.getByRole('button', { name: 'Copy the Mothtrap URL' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Copy the Mothtrap browser key' }),
        ).toBeVisible();

        // The page has no Sentry or Rollbar values.
        await expect(main.getByText(/Sentry|Rollbar/)).toHaveCount(0);

        // QA-a11y-5: the test command takes keyboard focus, so a keyboard
        // can scroll it.
        const command = main.getByRole('group', { name: 'Test command' });
        await command.focus();
        await expect(command).toBeFocused();
        await expect(command).toContainText('/api/ingest/v1/batch');
        await expect(command).toContainText('Bearer mts_...');

        await checkEveryViewport(page, 'setup-guide-other');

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
                    title: 'RuntimeException: Mothtrap test event',
                    received_at: new Date().toISOString(),
                };
            }

            await route.fulfill({ response, json: body });
        });

        await page.goto(`/projects/${id}/first-event`);
        const main = page.getByRole('main');
        await expect(
            main.getByText(`Send the first error to ${name}.`),
        ).toBeVisible();

        const status = main
            .getByRole('status')
            .filter({ hasText: /first event|live updates/i });
        await expect(status).toContainText('Waiting for the first event');
        await expect.poll(() => polls).toBeGreaterThan(1);
        // The same state is below the last necessary step.
        await expect(
            main.getByText('Mothtrap waits for the error.'),
        ).toBeVisible();
        await checkEveryViewport(page, 'setup-guide-waiting');

        mode = 'fail';
        await expect(status).toContainText('Live updates paused.');
        await expectNoAxeViolations(page);

        mode = 'event';
        await main.getByRole('button', { name: 'Resume updates' }).click();
        await expect(status).toContainText('First event received');
        await expect(status).toContainText(
            'RuntimeException: Mothtrap test event',
        );
        await expect(main.getByRole('link', { name: 'Read it' })).toBeVisible();
        await expect(
            main.getByRole('link', { name: 'Connect an AI agent' }),
        ).toHaveAttribute('href', '/settings/agents');
        await expectNoAxeViolations(page);

        await main.getByRole('link', { name: 'Open the issue' }).click();
        await expect(page).toHaveURL(
            new RegExp(`/issues/${issues.systemFrames}$`),
        );
    });

    test('says what to check after one minute with no error', async ({
        page,
    }) => {
        await page.clock.install();
        await logInOnce(page, fixtures().users.owner);
        created = await createProject(
            page,
            `Setup guide late e2e ${Date.now()}`,
            'python',
        );
        await page.goto(`/projects/${created.id}/first-event`);

        const main = page.getByRole('main');
        await expect(
            main.getByText('Mothtrap waits for the error.'),
        ).toBeVisible();
        await page.clock.runFor(61_000);
        await expect(
            main.getByText('No error arrived yet. Check these things:'),
        ).toBeVisible();
        await expect(main.getByText('[mothtrap]').last()).toBeVisible();
        // The guide has a real key now, so the list does not name the key.
        const check = main.getByText(/has your key, not/);
        await expect(check).toHaveCount(0);

        await page.reload();
        await page.clock.runFor(61_000);
        await expect(check).toBeVisible();
    });

    test('with no platform, the page says that the new key is ready', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        created = await createProject(
            page,
            `Setup guide choice e2e ${Date.now()}`,
            null,
        );
        await page.goto(`/projects/${created.id}/first-event`);

        const main = page.getByRole('main');
        const note = main.getByText(/Your new server key is ready\./);
        await expect(note).toBeVisible();
        await expect(main.getByRole('tab', { selected: true })).toHaveCount(0);
        await checkEveryViewport(page, 'setup-guide-choice');

        // The focus of the keyboard does not choose an app. Enter does.
        await main.getByRole('tab', { name: 'Laravel' }).focus();
        await page.keyboard.press('ArrowRight');
        await expect(main.getByRole('tab', { name: 'PHP' })).toBeFocused();
        await expect(main.getByRole('tab', { selected: true })).toHaveCount(0);
        await page.keyboard.press('Enter');
        await expect(note).toHaveCount(0);
        await expect(
            main.getByRole('group', { name: 'Code of step 2' }),
        ).toContainText(/mts_[0-9a-f]{32}/);
    });

    test('a new server key goes into the steps and keeps the focus', async ({
        page,
    }) => {
        const name = `Setup guide keys e2e ${Date.now()}`;

        await logInOnce(page, fixtures().users.owner);
        created = await createProject(page, name, 'php');
        const id = created.id;

        await page.goto(`/projects/${id}/first-event`);

        const main = page.getByRole('main');
        const block = main.getByRole('group', { name: 'Code of step 2' });

        // The key of the new project shows one time. No storage has it, so a
        // reload removes it.
        await expect(block).toContainText(/mts_[0-9a-f]{32}/);
        await page.reload();
        await expect(block).toContainText('mts_...');

        // A double click makes one key.
        let posts = 0;
        page.on('request', (request) => {
            if (request.method() === 'POST' && /\/keys$/.test(request.url())) {
                posts++;
            }
        });
        await main
            .getByRole('button', { name: 'Make a new server key' })
            .dblclick();
        await expect(block).toContainText(/mts_[0-9a-f]{32}/);
        await expect(
            main.getByText(/Your new server key is in the code below/),
        ).toBeFocused();
        expect(posts).toBe(1);
        await expect(
            main.getByRole('button', { name: 'Copy the code of step 2' }),
        ).toBeVisible();
        await expectNoAxeViolations(page);
    });
});
