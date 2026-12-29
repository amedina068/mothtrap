import { expect, test, type Page, type Route } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from '../fixtures';

/**
 * The muted demo issue of Storefront. It has 12 stored events, and the page
 * opens at the latest one.
 */
function mutedIssue(): { path: string; otherProjectPath: string } {
    const { projects, issues } = fixtures();
    const storefront = projects.find(({ name }) => name === 'Storefront');
    const other = projects.find(({ name }) => name !== 'Storefront');

    if (!storefront || !other) {
        throw new Error('The e2e seed has no Storefront and second project.');
    }

    return {
        path: `/projects/${storefront.id}/issues/${issues.muted}`,
        otherProjectPath: `/projects/${other.id}/issues/${issues.muted}`,
    };
}

/** Sends each partial reload of the issue page that names `prop` to `handle`. */
async function routePartial(
    page: Page,
    prop: string,
    handle: (route: Route) => Promise<void>,
): Promise<void> {
    await page.route(
        (url) => url.pathname === mutedIssue().path,
        async (route) => {
            const only = await route
                .request()
                .headerValue('x-inertia-partial-data');

            if (only?.split(',').includes(prop)) {
                await handle(route);
            } else {
                await route.continue();
            }
        },
    );
}

async function openIssue(page: Page): Promise<void> {
    await logInOnce(page, fixtures().users.owner);
    await page.goto(mutedIssue().path);
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
}

function fact(page: Page, label: string) {
    return page.getByRole('main').locator(`dt:text-is("${label}") + dd`);
}

/** The id of the event on the page, in "Raw event". */
function eventIdOf(page: Page) {
    return page
        .getByRole('main')
        .getByRole('region', { name: 'Raw event' })
        .locator('code')
        .first();
}

test.describe('issue page', () => {
    // A route handler can still run when a test times out (B-037).
    test.afterEach(async ({ page }) => {
        await page.unrouteAll({ behavior: 'ignoreErrors' });
    });

    test('shows the summary and steps through the events', async ({
        page,
        context,
    }) => {
        await context.grantPermissions(['clipboard-read', 'clipboard-write']);
        await openIssue(page);

        const title = await page
            .getByRole('heading', { level: 1 })
            .textContent();
        await expect(page).toHaveTitle(`${title} - Mothtrap`);
        const main = page.getByRole('main');
        await expect(main.getByText(/^Level /)).toBeAttached();
        await expect(main.getByText('Muted', { exact: true })).toBeVisible();
        await expect(
            main
                .getByRole('group', { name: 'Issue actions' })
                .getByRole('button', { name: 'Unmute' }),
        ).toBeVisible();
        await expect(fact(page, 'Events')).toHaveText(/^[\d,]+$/);
        await expect(fact(page, 'Users')).toHaveText(/^[\d,]+$/);
        // A new count is announced.
        await expect(
            main
                .locator('dl > div')
                .filter({ has: page.locator('dt:text-is("Events")') }),
        ).toHaveAttribute('aria-live', 'polite');
        await expect(fact(page, 'First seen').locator('time')).toBeVisible();
        await expect(fact(page, 'Last seen').locator('time')).toBeVisible();
        await expect(fact(page, 'Last seen')).toContainText(/\d{4}\.\d+\.\d+/);
        await expect(
            main.getByRole('region', { name: 'Events over time' }),
        ).toContainText(/events? in the last 24 hours\./);

        const nav = page.getByRole('navigation', {
            name: 'Events of the issue',
        });
        const eventId = eventIdOf(page);
        const latestId = (await eventId.textContent()) ?? '';
        await main.getByRole('button', { name: 'Copy the event ID' }).click();
        expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
            latestId,
        );
        await main.getByRole('button', { name: 'Copy the link' }).click();
        expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
            `${new URL(page.url()).origin}${mutedIssue().path}?event=${latestId}`,
        );

        // QA-a11y-5: a step with no event is a disabled button.
        for (const name of ['Newer event', 'Latest event']) {
            await expect(nav.getByRole('button', { name })).toHaveAttribute(
                'aria-disabled',
                'true',
            );
        }

        await checkEveryViewport(page, 'issue-detail');

        await nav.getByRole('link', { name: 'Older event' }).click();
        await expect(page).toHaveURL(/\?event=[0-9a-f-]{36}$/);
        await expect(eventId).not.toHaveText(latestId);
        await expect(
            nav.getByRole('link', { name: 'Newer event' }),
        ).toBeVisible();

        // The keyboard keeps its place when the step becomes disabled.
        await nav.getByRole('link', { name: 'Oldest event' }).focus();
        await page.keyboard.press('Enter');
        const oldest = nav.getByRole('button', { name: 'Oldest event' });
        await expect(oldest).toHaveAttribute('aria-disabled', 'true');
        await expect(oldest).toBeFocused();
        await expect(
            nav.getByRole('button', { name: 'Older event' }),
        ).toHaveAttribute('aria-disabled', 'true');
    });

    test('updates the counts in place and pauses after a failed poll', async ({
        page,
    }) => {
        await page.addInitScript(() => {
            Object.assign(window, { __MOTHTRAP_LIVE_POLL_MS__: 300 });
        });
        let fail = false;
        await routePartial(page, 'counts', async (route) => {
            if (fail) {
                await route.fulfill({ status: 500, body: 'Server error' });

                return;
            }

            const response = await route.fetch();
            const body = await response.json();
            body.props.counts.times_seen = 123456;
            await route.fulfill({ response, json: body });
        });

        await openIssue(page);
        const paused = page.getByRole('main').getByText('Live updates paused.');
        await expect(fact(page, 'Events')).toHaveText('123,456');
        await expect(paused).toHaveCount(0);

        fail = true;
        await expect(paused).toBeVisible();
        await expectNoAxeViolations(page);

        fail = false;
        await page.getByRole('button', { name: 'Resume updates' }).click();
        await expect(paused).toHaveCount(0);
        await page.unrouteAll({ behavior: 'ignoreErrors' });
    });

    test('shows a skeleton for the chart, then an error with Try again', async ({
        page,
    }) => {
        let release: () => void = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));
        let rescue = true;
        await routePartial(page, 'chart', async (route) => {
            await held;
            const response = await route.fetch();
            const body = await response.json();

            if (rescue) {
                // The server rescues a failed deferred prop: the response
                // has no `chart` and names it in `rescuedProps`.
                delete body.props.chart;
                body.rescuedProps = ['chart'];
            }

            await route.fulfill({ response, json: body });
        });

        await openIssue(page);
        const chart = page
            .getByRole('main')
            .getByRole('region', { name: 'Events over time' });
        await expect(chart.getByRole('status')).toHaveText(
            'Loading events over time',
        );
        // The rest of the page shows while the chart loads.
        await expect(
            page.getByRole('navigation', { name: 'Events of the issue' }),
        ).toBeVisible();
        await expectNoAxeViolations(page);

        release();
        await expect(chart.getByRole('alert')).toContainText(
            'The event chart did not load.',
        );
        await expectNoAxeViolations(page);

        rescue = false;
        await chart.getByRole('button', { name: 'Try again' }).click();
        await expect(chart).toContainText(/in the last 14 days\./);
        await page.unrouteAll({ behavior: 'ignoreErrors' });
    });

    test('answers 404 for an issue of another project and opens the newest event for a deleted event', async ({
        page,
    }) => {
        await openIssue(page);
        const { path, otherProjectPath } = mutedIssue();
        // An event id that no event has: the real id with a new last digit.
        const latestId = (await eventIdOf(page).textContent()) ?? '';
        const missingId = `${latestId.slice(0, -1)}${latestId.endsWith('0') ? '1' : '0'}`;

        const response = await page.goto(otherProjectPath);
        expect(response?.status()).toBe(404);
        await expect(
            page.getByRole('heading', { name: 'We cannot find this page' }),
        ).toBeVisible();

        await page.goto(`${path}?event=${missingId}`);
        await expect(page).toHaveURL(new RegExp(`${path}$`));
        await expect(
            page.getByText(
                'The event of this link is deleted. This is the newest event.',
            ),
        ).toBeVisible();
        await expect(eventIdOf(page)).toHaveText(latestId);
    });
});

test.describe('issue page on a phone', () => {
    test.use({
        viewport: { width: 360, height: 740 },
        isMobile: true,
        hasTouch: true,
    });

    test('shows the four numbers in 2 x 2 with 44 px event steps', async ({
        page,
    }) => {
        await openIssue(page);

        // One call reads the four places. A deferred part above can load
        // between two calls and move the numbers.
        const boxes = await page
            .getByRole('main')
            .locator('dt + dd')
            .evaluateAll((values) =>
                ['Events', 'Users', 'First seen', 'Last seen'].map((label) =>
                    values
                        .find(
                            (value) =>
                                value.previousElementSibling?.textContent ===
                                label,
                        )
                        ?.getBoundingClientRect()
                        .toJSON(),
                ),
            );
        expect(boxes.every(Boolean)).toBe(true);
        expect(new Set(boxes.map((box) => box.x)).size).toBe(2);
        expect(boxes[0].y).toBe(boxes[1].y);
        expect(boxes[2].y).toBe(boxes[3].y);

        // QA-mobile-2: the event steps are 44 px on a touch screen.
        const nav = page.getByRole('navigation', {
            name: 'Events of the issue',
        });
        const older = await nav
            .getByRole('link', { name: 'Older event' })
            .boundingBox();
        expect(older?.height).toBeGreaterThanOrEqual(44);
        expect(older?.width).toBeGreaterThanOrEqual(44);
        // One row: the oldest and the latest event are on a wide screen.
        await expect(
            nav.getByRole('link', { name: 'Oldest event' }),
        ).toBeHidden();
    });
});
