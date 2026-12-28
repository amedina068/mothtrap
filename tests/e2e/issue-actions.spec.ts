import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectMenuAxeClean,
    expectNoAxeViolations,
    fixtures,
    jsonHeaders,
    logInOnce,
} from './fixtures';

const HOUR = 3_600_000;

function storefrontId(): number {
    const project = fixtures().projects.find(
        ({ name }) => name === 'Storefront',
    );

    if (!project) {
        throw new Error('The e2e seed has no Storefront project.');
    }

    return project.id;
}

// The unresolved Storefront issue that a test changes. afterEach puts it
// back, also after a failure (B-037).
let changedIssue: string | null = null;

/**
 * Opens the first unresolved demo issue of Storefront as the owner. The
 * issues that `mothtrap e2e:seed` adds have no release and other specs read
 * them, so the tests do not use them.
 */
async function openUnresolvedIssue(page: Page): Promise<string> {
    await logInOnce(page, fixtures().users.owner);
    await page.goto(`/projects/${storefrontId()}/issues`);
    const seeded = Object.values(fixtures().issues);
    const links = page.getByRole('main').locator('a[href*="/issues/"]');
    // The page renders on the client, so wait for the rows.
    await expect(links.first()).toBeVisible();
    const paths = await links.evaluateAll((links) =>
        links.map((link) => new URL((link as HTMLAnchorElement).href).pathname),
    );
    const path = paths.find((item) => {
        const id = /\/issues\/(\d+)$/.exec(item)?.[1];

        return id !== undefined && !seeded.includes(Number(id));
    });

    if (!path) {
        throw new Error('Storefront has no unresolved demo issue.');
    }

    await page.goto(path);
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

    return path;
}

function actions(page: Page) {
    return page.getByRole('group', { name: 'Issue actions' });
}

function button(page: Page, name: string) {
    return actions(page).getByRole('button', { name, exact: true });
}

function badge(page: Page, text: string | RegExp) {
    return page.getByRole('main').getByText(text, { exact: true }).first();
}

async function clickUndo(page: Page, message: string | RegExp): Promise<void> {
    await page
        .locator('[data-sonner-toast]')
        .filter({ hasText: message })
        .getByRole('button', { name: 'Undo' })
        .click();
}

test.describe('issue actions', () => {
    test.afterEach(async ({ page }) => {
        await page.unrouteAll({ behavior: 'ignoreErrors' });

        if (changedIssue !== null) {
            await page.request.post(`${changedIssue}/status`, {
                headers: await jsonHeaders(page),
                data: { status: 'unresolved', assignee_id: null },
            });
            changedIssue = null;
        }
    });

    test('a member with no update right sees a sentence in place of the actions', async ({
        page,
    }) => {
        // No role is read-only for issues yet (see tests/e2e/fixtures.ts),
        // so the test turns off `can.update` in the page data.
        await page.route(
            (url) => /\/issues\/\d+$/.test(url.pathname),
            async (route) => {
                const response = await route.fetch();
                const body = (await response.text()).replace(
                    /("can":\{"update":)true/,
                    '$1false',
                );
                await route.fulfill({ response, body });
            },
        );
        await openUnresolvedIssue(page);

        await expect(
            page
                .getByRole('main')
                .getByText(
                    'You can view this issue. Ask an admin to change its status.',
                ),
        ).toBeVisible();
        await expect(actions(page)).toHaveCount(0);
        await expect(
            page
                .getByRole('main')
                .getByRole('button', { name: /^(Resolve|Mute|Assign)/ }),
        ).toHaveCount(0);
    });

    test('works with the keyboard: next issue, assign, resolve and help', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto(`/projects/${storefrontId()}/issues`);
        const titles = page
            .getByRole('main')
            .locator('a[href*="/issues/"]:visible');
        await expect(titles.first()).toBeVisible();
        await titles.first().click();
        const next = page.getByRole('link', { name: 'Next issue' });
        const second = await next.getAttribute('href');
        expect(second).toMatch(/\/issues\/\d+$/);
        const first = new URL(page.url()).pathname;

        await page.keyboard.press('k');
        await expect(
            page
                .locator('[data-sonner-toast]')
                .filter({ hasText: 'First issue of this page.' }),
        ).toBeVisible();
        await expect(page).toHaveURL(new RegExp(`${first}$`));

        await page.keyboard.press('j');
        await expect(page).toHaveURL(new RegExp(`${second}$`));
        await expect(
            page.getByRole('link', { name: 'Previous issue' }),
        ).toHaveAttribute('href', first);
        await page.keyboard.press('k');
        await expect(page).toHaveURL(new RegExp(`${first}$`));

        await openUnresolvedIssue(page).then((path) => (changedIssue = path));
        await page.keyboard.press('a');
        await expect(page.getByRole('menu')).toBeVisible();
        await page.keyboard.press('Escape');
        await expect(
            actions(page).getByRole('button', { name: /^Assign/ }),
        ).toBeFocused();

        await page.keyboard.press('?');
        const help = page.getByRole('dialog', { name: 'Keyboard shortcuts' });
        await expect(help.getByText('Resolve the issue')).toBeVisible();
        await expectNoAxeViolations(page);
        await page.keyboard.press('Escape');
        await expect(help).toBeHidden();
        await expect(
            actions(page).getByRole('button', { name: /^Assign/ }),
        ).toBeFocused();

        await page.keyboard.press('e');
        await expect(button(page, 'Unresolve')).toBeFocused();
        await clickUndo(page, /^MOTH-\d+ resolved\./);
        await expect(button(page, 'Resolve')).toBeVisible();
    });

    test('shows the full name of the issue in the header at 360 px', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.setViewportSize({ width: 360, height: 800 });
        await page.goto(`/projects/${storefrontId()}/issues`);
        const titles = page
            .getByRole('main')
            .locator('a[href*="/issues/"]:visible');
        await titles.first().click();
        await expect(
            page.getByRole('link', { name: 'Next issue' }),
        ).toBeVisible();

        const trail = page.getByRole('navigation', { name: 'Breadcrumb' });
        const current = trail.locator('[aria-current="page"]');
        await expect(current).toHaveText(/^MOTH-\d+$/);
        expect(
            await current.evaluate(
                (node) => node.scrollWidth <= node.clientWidth,
            ),
        ).toBe(true);
        await expect(trail.getByRole('link', { name: 'Issues' })).toBeHidden();

        await page.setViewportSize({ width: 1280, height: 800 });
        await expect(trail.getByRole('link', { name: 'Issues' })).toBeVisible();
    });

    test('resolves the issue, then Undo makes it unresolved again', async ({
        page,
    }) => {
        await page.clock.install();
        changedIssue = await openUnresolvedIssue(page);

        await button(page, 'Resolve').click();
        await expect(badge(page, 'Resolved')).toBeVisible();
        // QA-a11y-4: focus moves to the button of the new state.
        await expect(button(page, 'Unresolve')).toBeFocused();

        // A clicked toast stays on screen for 200 ms. On a fast server the
        // Undo answer comes first, while the focus is still on Undo. The
        // paused clock keeps the toast, so the test does not depend on
        // the speed of the server.
        await page.clock.pauseAt(Date.now() + 1_000);
        await clickUndo(page, /^MOTH-\d+ resolved\./);
        await expect(button(page, 'Resolve')).toBeFocused();
        await page.clock.resume();
    });

    test('mutes until a date with the keyboard, and shows the error of a past date', async ({
        page,
    }) => {
        changedIssue = await openUnresolvedIssue(page);

        await button(page, 'More mute options').focus();
        await page.keyboard.press('Enter');
        const menu = page.getByRole('menu');
        await expect(menu).toContainText(
            'A muted issue sends no alert until it comes back.',
        );
        await expectMenuAxeClean(page);
        // The arrow keys move through the items. The menu moves the focus a
        // moment after the key, so each step waits for its item.
        for (const name of [
            'For 1 hour',
            'For 24 hours',
            'For 7 days',
            'Until a date…',
        ]) {
            await page.keyboard.press('ArrowDown');
            await expect(menu.getByRole('menuitem', { name })).toBeFocused();
        }
        await page.keyboard.press('Enter');

        const dialog = page.getByRole('dialog', { name: 'Mute until a date' });
        const input = dialog.getByLabel('End of the mute');
        await input.fill('2020-01-01T10:00');
        await dialog.getByRole('button', { name: 'Mute', exact: true }).click();
        await expect(input).toHaveAttribute('aria-invalid', 'true');
        await expect(input).toHaveAccessibleDescription(
            'Choose a time in the future.',
        );
        await expectNoAxeViolations(page);

        await input.fill(`${new Date().getFullYear() + 1}-01-01T10:00`);
        await dialog.getByRole('button', { name: 'Mute', exact: true }).click();
        await expect(dialog).toHaveCount(0);
        await expect(badge(page, /^Muted/)).toBeVisible();
        await expect(button(page, 'Unmute')).toBeFocused();

        await button(page, 'Unmute').click();
        await expect(button(page, 'Resolve')).toBeFocused();

        // The dialog opens empty each time. Cancel gives the focus back.
        await button(page, 'More mute options').click();
        await page.getByRole('menuitem', { name: 'Until a date…' }).click();
        await expect(input).toHaveValue('');
        await expect(input).not.toHaveAttribute('aria-invalid');
        await dialog.getByRole('button', { name: 'Cancel' }).click();
        await expect(dialog).toHaveCount(0);
        await expect(button(page, 'More mute options')).toBeFocused();
    });

    test('mutes with one click until it gets worse, and until more events', async ({
        page,
    }) => {
        changedIssue = await openUnresolvedIssue(page);
        const main = page.getByRole('main');

        await button(page, 'Mute').click();
        await expect(
            main.getByText(/^until it gets worse: [\d,]+ events in one hour$/),
        ).toBeVisible();
        await expect(button(page, 'Unmute')).toBeFocused();
        await clickUndo(
            page,
            /^MOTH-\d+ muted\. It comes back if it gets worse\./,
        );
        await expect(button(page, 'Mute')).toBeVisible();

        await button(page, 'More mute options').click();
        await page
            .getByRole('menuitem', { name: 'Until more events…' })
            .click();
        const dialog = page.getByRole('dialog', {
            name: 'Mute until more events',
        });
        const input = dialog.getByLabel('Number of events');
        await expect(input).toHaveValue('100');
        await input.fill('0');
        await input.press('Enter');
        await expect(input).toHaveAccessibleDescription(
            'Enter a number from 1 to 1,000,000.',
        );
        await expectNoAxeViolations(page);
        await input.fill('250');
        await input.press('Enter');
        await expect(
            main.getByText('until 250 more events (0 until now)'),
        ).toBeVisible();
        await expect(button(page, 'Unmute')).toBeFocused();
        await checkEveryViewport(page, 'issue-muted');
        await expect(
            main.getByText('muted the issue until 250 more events'),
        ).toBeVisible();
    });

    test('assigns the issue with a visible label, then Undo removes the assignee', async ({
        page,
    }) => {
        changedIssue = await openUnresolvedIssue(page);
        const owner = fixtures().users.owner.name;

        // QA-non-technical-3: the control has a visible label.
        await expect(button(page, 'Assign')).toHaveText('Assign');
        await button(page, 'Assign').click();
        await page.getByRole('menuitemradio', { name: owner }).click();
        await expect(button(page, `Assignee: ${owner}`)).toBeVisible();

        await clickUndo(page, /^MOTH-\d+ assigned\./);
        await expect(button(page, 'Assign')).toBeVisible();
    });

    test('every menu item of the toolbar works', async ({ page }) => {
        test.slow();
        changedIssue = await openUnresolvedIssue(page);
        await checkEveryViewport(page, 'issue-actions');

        await button(page, 'More resolve options').click();
        const menu = page.getByRole('menu');
        await expect(
            menu.getByRole('menuitem', { name: 'Resolve now' }),
        ).toBeVisible();
        await menu
            .getByRole('menuitem', { name: /^Resolve in the next release/ })
            .click();
        await expect(badge(page, /^Resolved in /)).toBeVisible();
        await clickUndo(page, /^MOTH-\d+ resolved in /);
        await expect(button(page, 'Resolve')).toBeVisible();

        const presets: [string, number | null][] = [
            ['For 1 hour', 1],
            ['For 24 hours', 24],
            ['For 7 days', 168],
            ['Until I unmute it', null],
        ];

        for (const [item, hours] of presets) {
            await button(page, 'More mute options').click();
            const sent = page.waitForRequest(
                (request) =>
                    request.method() === 'POST' &&
                    request.url().endsWith('/status'),
            );
            const clicked = Date.now();
            await page.getByRole('menuitem', { name: item }).click();
            const mutedUntil = (await sent).postDataJSON().muted_until;

            if (hours === null) {
                expect(mutedUntil, item).toBeNull();
            } else {
                const offset = Date.parse(mutedUntil) - clicked;
                expect(offset, item).toBeGreaterThan(hours * HOUR - 60_000);
                expect(offset, item).toBeLessThan(hours * HOUR + 60_000);
            }

            await button(page, 'Unmute').click();
            await expect(button(page, 'Resolve')).toBeVisible();
        }

        const owner = fixtures().users.owner.name;
        await button(page, 'Assign').click();
        await page.getByRole('menuitemradio', { name: owner }).click();
        // A click on the trigger while the old menu still closes does not
        // open the menu again. Wait until the menu is gone and the save ended.
        await expect(page.getByRole('menu')).toHaveCount(0);
        await expect(button(page, `Assignee: ${owner}`)).toBeEnabled();
        await button(page, `Assignee: ${owner}`).click();
        await page
            .getByRole('menuitem', { name: 'Remove the assignee' })
            .click();
        await expect(button(page, 'Assign')).toBeVisible();
    });
});

test.describe('issue actions on a phone', () => {
    test.use({
        viewport: { width: 360, height: 740 },
        isMobile: true,
        hasTouch: true,
    });

    test('the action buttons are 44 px in one row, with no sideways scroll', async ({
        page,
    }) => {
        await openUnresolvedIssue(page);

        // QA-mobile-2: each action is 44 px on a touch screen.
        for (const name of [
            'Resolve',
            'More resolve options',
            'Mute',
            'More mute options',
            'More actions',
        ]) {
            const box = await button(page, name).boundingBox();
            expect(box?.height, name).toBeGreaterThanOrEqual(44);
            expect(box?.width, name).toBeGreaterThanOrEqual(44);
        }

        // One row, so the stack trace comes sooner.
        const rows = await actions(page)
            .getByRole('button')
            .evaluateAll(
                (buttons) =>
                    new Set(
                        buttons.map((item) =>
                            Math.round(item.getBoundingClientRect().top),
                        ),
                    ).size,
            );
        expect(rows).toBe(1);
        expect(
            await page.evaluate(() => document.documentElement.scrollWidth),
        ).toBe(360);
    });
    test('assigns and asks before a delete in "More actions"', async ({
        page,
    }) => {
        await openUnresolvedIssue(page);

        await button(page, 'More actions').tap();
        await page.getByRole('menuitem', { name: /^Assign/ }).tap();
        const members = page.getByRole('menu');
        await expect(members.getByText('Assign to')).toBeVisible();
        await expect(
            members.getByRole('menuitemradio').first(),
        ).toBeInViewport();
        await page.keyboard.press('Escape');
        await expect(members).toHaveCount(0);

        // The key opens the members with no step between.
        await page.keyboard.press('a');
        await expect(members.getByText('Assign to')).toBeVisible();
        await page.keyboard.press('Escape');
        await expect(members).toHaveCount(0);

        await button(page, 'More actions').tap();
        await page.getByRole('menuitem', { name: /^Delete…/ }).tap();
        const dialog = page.getByRole('alertdialog');
        await expect(dialog).toBeVisible();
        await dialog.getByRole('button', { name: 'Cancel' }).tap();
        await expect(dialog).toHaveCount(0);
        await expect(button(page, 'More actions')).toBeFocused();
    });
});
