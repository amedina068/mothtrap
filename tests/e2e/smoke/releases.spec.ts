import { expect, test, type Page, type Route } from '@playwright/test';

import {
    checkEveryViewport,
    createProject,
    deleteProject,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
    type E2eProject,
} from '../fixtures';

/**
 * "Checkout web" has 26 releases in the e2e seed: the 4 demo releases and
 * 2026.12.2 to 2026.12.23. The page shows 25 rows, newest first, so the
 * oldest demo release, 2026.11.4, is alone on the second page.
 */
function checkoutWeb(): E2eProject {
    const project = fixtures().projects.find(
        (item) => item.name === 'Checkout web',
    );

    if (!project) {
        throw new Error('The e2e seed has no "Checkout web" project.');
    }

    return project;
}

async function openReleases(page: Page, projectId: number): Promise<void> {
    await page.goto(`/projects/${projectId}/releases`);
    await expect(
        page.getByRole('heading', { level: 1, name: 'Releases' }),
    ).toBeVisible();
}

/** The table row of one release version. */
function releaseRow(page: Page, version: string) {
    return page.getByRole('row').filter({
        has: page.getByRole('link', { name: version, exact: true }),
    });
}

/**
 * Sends the partial reload of the rows of the second page to `handle`.
 * Every other request goes on.
 */
async function routeSecondPage(
    page: Page,
    handle: (route: Route) => Promise<void>,
): Promise<void> {
    await page.route('**/releases?page=2', async (route) => {
        const only = await route
            .request()
            .headerValue('x-inertia-partial-data');

        if (only === 'releases') {
            await handle(route);
        } else {
            await route.continue();
        }
    });
}

/** B-044: after a page change, the h1 has the focus, not the body. */
async function expectHeadingFocused(page: Page): Promise<void> {
    await expect(
        page.getByRole('heading', { level: 1, name: 'Releases' }),
    ).toBeFocused();
}

test.describe('releases page', () => {
    // A route handler can still run when a test times out (B-037).
    test.afterEach(async ({ page }) => {
        await page.unrouteAll({ behavior: 'ignoreErrors' });
    });

    test('lists the releases in a table with the event times', async ({
        page,
    }) => {
        const project = checkoutWeb();
        await logInOnce(page, fixtures().users.owner);
        await openReleases(page, project.id);

        const table = page.getByRole('table');
        for (const name of [
            'Version',
            'First event',
            'Last event',
            'Events',
            'New issues',
            'Last deploy',
        ]) {
            await expect(
                table.getByRole('columnheader', { name, exact: true }),
            ).toBeAttached();
        }
        // The header row and 25 rows.
        await expect(table.getByRole('row')).toHaveCount(26);

        // A version opens the page of that release.
        const row = releaseRow(page, '2026.12.1');
        await expect(
            row.getByRole('link', { name: '2026.12.1', exact: true }),
        ).toHaveAttribute(
            'href',
            new RegExp(`/projects/${project.id}/releases/\\d+$`),
        );

        // QA-ux-6: the event times use Time: a tab stop with the ISO time.
        const times = row.locator('time');
        await expect(times).toHaveCount(2);
        for (const time of await times.all()) {
            await expect(time).toHaveAttribute('datetime', /Z$/);
            await expect(time).toHaveAttribute('tabindex', '0');
        }

        // The cells: version, first event, last event, events, new issues,
        // last deploy. The e2e seed has no deploys.
        const cells = row.getByRole('cell');
        await expect(cells.nth(3)).toHaveText(/^[1-9][\d,.K]*$/);
        await expect(cells.nth(4)).toHaveText(/^[1-9][\d,.K]*$/);
        await expect(cells.nth(5)).toHaveText('No deploys');

        // A release with no stored events says so, and counts 0.
        const empty = releaseRow(page, '2026.12.23');
        await expect(empty.getByText('No events')).toHaveCount(2);
        await expect(empty.getByRole('cell').nth(3)).toHaveText('0');
        await expect(empty.getByRole('cell').nth(4)).toHaveText('0');

        await checkEveryViewport(page, 'releases-index');
    });

    test('a click on a row opens the release, and the text stays selectable', async ({
        page,
        context,
    }) => {
        const project = checkoutWeb();
        await logInOnce(page, fixtures().users.owner);
        await openReleases(page, project.id);
        const row = releaseRow(page, '2026.12.1');
        const events = row.getByRole('cell').nth(3);
        const list = page.url();

        // A selection of the text does not open the release.
        const box = (await events.boundingBox())!;
        await page.mouse.move(box.x + 2, box.y + box.height / 2);
        await page.mouse.down();
        await page.mouse.move(box.x + box.width - 2, box.y + box.height / 2);
        await page.mouse.up();
        expect(
            await page.evaluate(() => String(window.getSelection())),
        ).not.toBe('');
        expect(page.url()).toBe(list);
        await page.evaluate(() => window.getSelection()?.empty());

        // The middle button opens a new tab.
        const [tab] = await Promise.all([
            context.waitForEvent('page'),
            events.click({ button: 'middle' }),
        ]);
        await expect(tab).toHaveURL(/\/releases\/\d+$/);
        await tab.close();
        expect(page.url()).toBe(list);

        await events.click();
        await expect(
            page.getByRole('heading', { level: 1, name: '2026.12.1' }),
        ).toBeVisible();
    });

    test('opens the page of a release with its deploys and its issues', async ({
        page,
    }) => {
        const project = checkoutWeb();
        await logInOnce(page, fixtures().users.owner);
        await openReleases(page, project.id);

        const row = releaseRow(page, '2026.12.1');
        const newIssues = (
            await row.getByRole('cell').nth(4).innerText()
        ).trim();
        await row.getByRole('link', { name: '2026.12.1', exact: true }).click();

        await expect(
            page.getByRole('heading', { level: 1, name: '2026.12.1' }),
        ).toBeVisible();
        const facts = page.getByRole('definition');
        await expect(facts.nth(0)).toHaveText(/^[1-9][\d,]*$/);
        // The list and the page count the new issues with different queries.
        expect(newIssues).toMatch(/^[1-9][\d,]*$/);
        await expect(facts.nth(1)).toHaveText(newIssues);
        await expect(facts.nth(2).locator('time')).toBeVisible();
        const started = page.getByRole('region', { name: 'New issues' });
        await expect(started.getByRole('link').first()).toHaveAttribute(
            'href',
            new RegExp(`/projects/${project.id}/issues/\\d+$`),
        );
        await expect(
            page.getByRole('heading', { level: 2, name: 'Deploys' }),
        ).toBeVisible();
        await expect(page.getByText('No deploys yet.')).toBeVisible();
        await expect(
            page.getByRole('heading', { level: 2, name: 'Source maps' }),
        ).toBeVisible();
        await expect(page.getByText('No source maps yet.')).toBeVisible();
        // The button opens the issues of the release, in every state.
        await expect(
            page.getByRole('link', { name: 'View the issues' }),
        ).toHaveAttribute(
            'href',
            new RegExp(
                `/projects/${project.id}/issues\\?release=2026\\.12\\.1&status=all$`,
            ),
        );
        await checkEveryViewport(page, 'release-show');
    });

    test('goes to the next page and back, and shows the busy rows', async ({
        page,
    }) => {
        const project = checkoutWeb();
        await logInOnce(page, fixtures().users.owner);

        let release: () => void = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));
        await routeSecondPage(page, async (route) => {
            await held;
            await route.continue();
        });

        await openReleases(page, project.id);
        await expect(page.getByText('1-25 of 26')).toBeVisible();

        await page.getByRole('link', { name: 'Next page' }).click();
        // The old rows stay, marked busy, until the new page loads.
        await expect(page.getByRole('table')).toHaveAttribute(
            'aria-busy',
            'true',
        );
        release();

        await expect(page).toHaveURL(/\/releases\?page=2$/);
        await expect(page.getByText('26-26 of 26')).toBeVisible();
        await expect(page.getByRole('table')).toHaveAttribute(
            'aria-busy',
            'false',
        );
        await expect(
            page.getByRole('link', { name: '2026.11.4', exact: true }),
        ).toBeVisible();
        await expect(page.getByRole('table').getByRole('row')).toHaveCount(2);
        // The last page has no Next link, so the focus moves to the h1.
        await expect(page.getByRole('link', { name: 'Next page' })).toHaveCount(
            0,
        );
        await expectHeadingFocused(page);

        await page.getByRole('link', { name: 'Previous page' }).click();
        await expect(page).toHaveURL(/\/releases\?page=1$/);
        await expect(
            page.getByRole('link', { name: '2026.12.23', exact: true }),
        ).toBeVisible();
    });

    for (const failure of [
        {
            name: 'a server error',
            fail: (route: Route) =>
                route.fulfill({ status: 500, body: 'Server error' }),
            message: 'The server had an error. Try again later.',
        },
        {
            name: 'a network failure',
            fail: (route: Route) => route.abort('internetdisconnected'),
            message:
                'The connection failed. Check the network, then try again.',
        },
    ]) {
        test(`shows an error with Try again after ${failure.name}`, async ({
            page,
        }) => {
            const project = checkoutWeb();
            await logInOnce(page, fixtures().users.owner);
            await routeSecondPage(page, failure.fail);

            await openReleases(page, project.id);
            await page.getByRole('link', { name: 'Next page' }).click();

            const alert = page.getByRole('main').getByRole('alert');
            await expect(alert).toContainText('The releases did not load.');
            await expect(alert).toContainText(failure.message);
            await expectNoAxeViolations(page);

            await page.unrouteAll({ behavior: 'wait' });
            await alert.getByRole('button', { name: 'Try again' }).click();

            await expect(page).toHaveURL(/\/releases\?page=2$/);
            await expect(
                page.getByRole('link', { name: '2026.11.4', exact: true }),
            ).toBeVisible();
            await expect(page.getByRole('main').getByRole('alert')).toHaveCount(
                0,
            );
            await expectHeadingFocused(page);
        });
    }

    test('a page past the end links to the first page', async ({ page }) => {
        const project = checkoutWeb();
        await logInOnce(page, fixtures().users.owner);
        await page.goto(`/projects/${project.id}/releases?page=9`);

        await expect(
            page.getByText('This page has no releases.'),
        ).toBeVisible();
        await expect(page.getByText('No releases yet.')).toHaveCount(0);
        await expectNoAxeViolations(page);

        await page.getByRole('link', { name: 'Go to the first page' }).click();
        await expect(
            page.getByRole('link', { name: '2026.12.23', exact: true }),
        ).toBeVisible();
        await expectHeadingFocused(page);
    });

    test.describe('on a project with no release', () => {
        // Kept at this level, so afterEach deletes the project also after a
        // timeout. A `finally` in the test body does not run after a timeout.
        let created: E2eProject | null = null;

        test.beforeEach(async ({ page }) => {
            await logInOnce(page, fixtures().users.owner);
            created = await createProject(page, `Releases e2e ${Date.now()}`);
        });

        test.afterEach(async ({ page }) => {
            if (created !== null) {
                await deleteProject(page, created);
                created = null;
            }
        });

        test('shows the empty state', async ({ page }) => {
            await openReleases(page, created!.id);

            await expect(page.getByText('No releases yet.')).toBeVisible();
            await expect(page.getByRole('table')).toHaveCount(0);
            await expect(
                page.getByRole('navigation', { name: 'Pagination' }),
            ).toHaveCount(0);

            await checkEveryViewport(page, 'releases-index-empty');
        });
    });
});

test.describe('releases page on a touch screen', () => {
    test.use({ hasTouch: true, isMobile: true });

    test('the release links are at least 44 px high', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.setViewportSize({ width: 360, height: 740 });
        await openReleases(page, checkoutWeb().id);

        // QA-mobile-2: each release link is a 44 px touch target.
        const links = await page.getByRole('table').getByRole('link').all();
        expect(links).toHaveLength(25);

        for (const link of links) {
            const box = await link.boundingBox();
            expect(box?.height).toBeGreaterThanOrEqual(44);
        }
    });
});
