import { expect, test, type Page } from '@playwright/test';

import {
    SELECT_ALL_ID,
    selectIssueId,
} from '@/components/issues/list/IssueTable';

import {
    checkEveryViewport,
    expectMenuAxeClean,
    fixtures,
    jsonHeaders,
    logInOnce,
} from './fixtures';

function storefrontId(): number {
    const project = fixtures().projects.find(
        ({ name }) => name === 'Storefront',
    );

    if (!project) {
        throw new Error('The e2e seed has no Storefront project.');
    }

    return project.id;
}

const issuesPath = () => `/projects/${storefrontId()}/issues`;

// The issues that a test changes. afterEach puts them back, also after a
// failure (B-037).
let changedIds: number[] = [];

/**
 * Opens the unresolved list as the owner and gives the ids of the rows in
 * the page order. `demo` has only the demo issues with no assignee, so
 * afterEach can put them back as they were. The issues that
 * `mothtrap e2e:seed` adds are not in it, because other specs read them.
 */
async function openList(
    page: Page,
): Promise<{ order: number[]; demo: number[] }> {
    await logInOnce(page, fixtures().users.owner);
    await page.goto(issuesPath());
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    const rows = page.getByRole('main').locator('tbody tr');
    await expect(rows.first()).toBeVisible();
    const list = await rows.evaluateAll((items) =>
        items.map((row) => ({
            id: Number(
                /\/issues\/(\d+)$/.exec(
                    row.querySelector('a')?.getAttribute('href') ?? '',
                )?.[1],
            ),
            unassigned: row.textContent?.includes('Nobody') ?? false,
        })),
    );
    const seeded = Object.values(fixtures().issues);

    return {
        order: list.map(({ id }) => id),
        demo: list
            .filter(({ id, unassigned }) => unassigned && !seeded.includes(id))
            .map(({ id }) => id),
    };
}

function checkbox(page: Page, id: number) {
    return page.locator(`#${selectIssueId(id)}`);
}

function bar(page: Page) {
    return page.getByRole('region', { name: 'Bulk actions' });
}

async function select(page: Page, ids: number[]): Promise<void> {
    for (const id of ids) {
        await checkbox(page, id).click();
    }

    changedIds = ids;
}

async function clickUndo(page: Page, message: string): Promise<void> {
    await page
        .locator('[data-sonner-toast]')
        .filter({ hasText: message })
        .getByRole('button', { name: 'Undo' })
        .click();
}

test.describe('bulk actions on the issue list', () => {
    test.afterEach(async ({ page }) => {
        await page.unrouteAll({ behavior: 'ignoreErrors' });

        if (changedIds.length > 0) {
            await page.request.post(`${issuesPath()}/bulk`, {
                headers: await jsonHeaders(page),
                data: {
                    ids: changedIds,
                    status: 'unresolved',
                    assignee_id: null,
                },
            });
            changedIds = [];
        }
    });

    test('resolves 2 issues, then Undo brings them back', async ({ page }) => {
        await page.clock.install();
        const { order, demo } = await openList(page);
        const ids = demo.slice(0, 2);
        await select(page, ids);

        await expect(
            page.getByRole('status').filter({ hasText: '2 issues selected.' }),
        ).toBeAttached();
        await expect(
            checkbox(page, ids[0]).locator('xpath=ancestor::tr'),
        ).toHaveAttribute('data-state', 'selected');
        await bar(page)
            .getByRole('button', { name: 'Resolve 2 issues' })
            .click();

        await expect(checkbox(page, ids[0])).toHaveCount(0);
        await expect(checkbox(page, ids[1])).toHaveCount(0);
        await expect(bar(page)).toHaveCount(0);
        // The focus moves to the row after the resolved rows.
        const start = order.indexOf(ids[0]);
        const next = order.slice(start).find((id) => !ids.includes(id));
        await expect(checkbox(page, next!)).toBeFocused();

        // A clicked toast stays on screen for 200 ms. The paused clock keeps
        // it, so the focus check does not depend on the speed of the server
        // (B-051).
        await page.clock.pauseAt(Date.now() + 1_000);
        await clickUndo(page, '2 issues resolved.');
        await expect(checkbox(page, ids[0])).toBeVisible();
        await expect(checkbox(page, ids[1])).toBeVisible();
        await expect(checkbox(page, ids[0])).not.toBeChecked();
        await expect(checkbox(page, ids[0])).toBeFocused();
        await page.clock.resume();
    });

    test('mutes and assigns with the shared menus, each with Undo', async ({
        page,
    }) => {
        const { demo } = await openList(page);
        const ids = demo.slice(0, 2);
        const owner = fixtures().users.owner.name;
        await select(page, ids);

        await bar(page).getByRole('button', { name: 'Assign' }).click();
        await expectMenuAxeClean(page);
        await page.getByRole('menuitemradio', { name: owner }).click();
        const row = checkbox(page, ids[0]).locator('xpath=ancestor::tr');
        await expect(row.getByText(owner).first()).toBeAttached();
        // The rows stay, so the selection stays for the next action.
        await expect(checkbox(page, ids[1])).toBeChecked();
        await clickUndo(page, '2 issues assigned.');
        await expect(row.getByText('Nobody')).toBeAttached();

        await bar(page)
            .getByRole('button', { name: 'More mute options' })
            .click();
        await expect(page.getByRole('menu')).toContainText(
            'A muted issue sends no alert until it comes back.',
        );
        await page.getByRole('menuitem', { name: 'For 1 hour' }).click();
        await expect(checkbox(page, ids[0])).toHaveCount(0);
        await clickUndo(page, '2 issues muted.');
        await expect(checkbox(page, ids[0])).toBeVisible();
        await expect(checkbox(page, ids[1])).toBeVisible();
    });

    test('the Undo toast does not cover the bulk bar at 360 and 1280 px', async ({
        page,
    }) => {
        // T-061a
        test.slow();
        const { demo } = await openList(page);
        const ids = demo.slice(0, 2);
        const owner = fixtures().users.owner.name;
        await select(page, ids);

        for (const width of [360, 1280]) {
            await page.setViewportSize({ width, height: 740 });
            await bar(page).getByRole('button', { name: 'Assign' }).click();
            await page.getByRole('menuitemradio', { name: owner }).click();
            const toast = page
                .locator('[data-sonner-toast]')
                .filter({ hasText: '2 issues assigned.' });
            await expect(toast).toBeVisible();

            for (const button of await bar(page).getByRole('button').all()) {
                const name = await button.textContent();
                // The toast slides in, so poll until it rests.
                await expect
                    .poll(
                        async () => {
                            const box = await button.boundingBox();

                            return button.evaluate(
                                (element, point) =>
                                    element.contains(
                                        document.elementFromPoint(
                                            point.x,
                                            point.y,
                                        ),
                                    ),
                                {
                                    x: box!.x + box!.width / 2,
                                    y: box!.y + box!.height / 2,
                                },
                            );
                        },
                        { message: `${name} at ${width} px` },
                    )
                    .toBe(true);
            }

            await clickUndo(page, '2 issues assigned.');
            await expect(
                checkbox(page, ids[0])
                    .locator('xpath=ancestor::tr')
                    .getByText('Nobody'),
            ).toBeAttached();
        }
    });

    test('shows the bar on every viewport, axe clean, and clears the selection', async ({
        page,
    }) => {
        test.slow();
        const { demo } = await openList(page);
        await checkbox(page, demo[0]).click();
        await expect(bar(page)).toBeVisible();

        await checkEveryViewport(page, 'issues-bulk');

        await bar(page)
            .getByRole('button', { name: 'Clear the selection' })
            .click();
        await expect(bar(page)).toHaveCount(0);
        await expect(
            page.getByRole('checkbox', {
                name: 'Select all issues on this page',
            }),
        ).toBeFocused();
    });

    test('offers a retry when the members do not load', async ({ page }) => {
        let rescue = true;

        await page.route('**/issues*', async (route) => {
            const partial = route.request().headers()['x-inertia-partial-data'];

            if (!rescue || !partial?.includes('members')) {
                await route.continue();

                return;
            }

            const response = await route.fetch();
            const body = await response.json();
            delete body.props.members;
            body.rescuedProps = ['members'];
            await route.fulfill({ response, json: body });
        });

        const { demo } = await openList(page);
        await checkbox(page, demo[0]).click();
        const message = bar(page)
            .getByRole('status')
            .filter({ hasText: 'The members did not load.' });
        await expect(message).toBeVisible();

        rescue = false;
        await message.getByRole('button', { name: 'Try again' }).click();
        await expect(
            bar(page).getByRole('button', { name: 'Assign' }),
        ).toBeEnabled();
        await expect(message).toHaveCount(0);
        // The retry button is gone, so the focus moves to Assign.
        await expect(
            bar(page).getByRole('button', { name: 'Assign' }),
        ).toBeFocused();
    });

    test('a member with no update right sees no checkboxes and a sentence', async ({
        page,
    }) => {
        // No role is read-only for issues yet (see tests/e2e/fixtures.ts),
        // so the test turns off `can.update` in the page data.
        await page.route(
            (url) => /\/projects\/\d+\/issues$/.test(url.pathname),
            async (route) => {
                const response = await route.fetch();
                const body = (await response.text()).replace(
                    /("can":\{"update":)true/,
                    '$1false',
                );
                await route.fulfill({ response, body });
            },
        );
        await openList(page);

        await expect(
            page
                .getByRole('main')
                .getByText(
                    'You can view these issues. Ask an admin to change their status.',
                ),
        ).toBeVisible();
        await expect(page.getByRole('checkbox')).toHaveCount(0);
    });
});

test.describe('bulk actions on a phone', () => {
    test.use({
        viewport: { width: 360, height: 740 },
        isMobile: true,
        hasTouch: true,
    });

    test('selects all issues of the page with touch, with 44 px targets and no sideways scroll', async ({
        page,
    }) => {
        // QA-mobile-1
        const { order } = await openList(page);
        const all = page.getByRole('checkbox', {
            name: 'Select all issues on this page',
        });
        await expect(all).toBeVisible();
        await page.locator(`label[for="${SELECT_ALL_ID}"]`).tap();

        await expect(all).toBeChecked();
        for (const id of order) {
            await expect(checkbox(page, id)).toBeChecked();
        }
        const count = order.length;
        await expect(
            bar(page).getByRole('button', { name: `Resolve ${count} issues` }),
        ).toBeInViewport();

        // QA-mobile-2: the checkbox targets and the bar buttons are 44 px.
        for (const target of [
            page.locator(`label[for="${SELECT_ALL_ID}"]`),
            page.locator(`label[for="${selectIssueId(order[0])}"]`),
            ...(await bar(page).getByRole('button').all()),
        ]) {
            const box = await target.boundingBox();
            expect(box?.height).toBeGreaterThanOrEqual(44);
            expect(box?.width).toBeGreaterThanOrEqual(44);
        }

        expect(
            await page.evaluate(() => document.documentElement.scrollWidth),
        ).toBe(360);
    });
});
