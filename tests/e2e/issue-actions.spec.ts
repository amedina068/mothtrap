import { expect, test, type Page } from '@playwright/test';

import {
    expectMenuAxeClean,
    expectNoAxeViolations,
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

// The unresolved Storefront issue that a test changes. afterEach puts it
// back, also after a failure (B-037).
let changedIssue: string | null = null;

/** Opens the first unresolved issue of Storefront as the owner. */
async function openUnresolvedIssue(page: Page): Promise<string> {
    await logInOnce(page, fixtures().users.owner);
    await page.goto(`/projects/${storefrontId()}/issues`);
    const path = await page
        .getByRole('main')
        .locator('a[href*="/issues/"]')
        .evaluateAll(
            (links) =>
                links
                    .map((link) => new URL((link as HTMLAnchorElement).href))
                    .find((url) => /\/issues\/\d+$/.test(url.pathname))
                    ?.pathname,
        );

    if (!path) {
        throw new Error('Storefront has no unresolved issue.');
    }

    await page.goto(path);
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

    return path;
}

function actions(page: Page) {
    return page.getByRole('group', { name: 'Issue actions' });
}

function badge(page: Page, text: string) {
    return page.getByRole('main').getByText(text, { exact: true }).first();
}

async function clickUndo(page: Page, message: string): Promise<void> {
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

    test('resolves the issue, then Undo makes it unresolved again', async ({
        page,
    }) => {
        changedIssue = await openUnresolvedIssue(page);

        await actions(page)
            .getByRole('button', { name: 'Resolve', exact: true })
            .click();
        await expect(badge(page, 'Resolved')).toBeVisible();
        // QA-a11y-4: focus moves to the button of the new state.
        await expect(
            actions(page).getByRole('button', {
                name: 'Unresolve',
                exact: true,
            }),
        ).toBeFocused();

        await clickUndo(page, 'Issue resolved.');
        await expect(badge(page, 'Unresolved')).toBeVisible();
        await expect(
            actions(page).getByRole('button', { name: 'Resolve', exact: true }),
        ).toBeFocused();
    });

    test('mutes until a date with the keyboard, and shows the error of a past date', async ({
        page,
    }) => {
        changedIssue = await openUnresolvedIssue(page);

        await actions(page)
            .getByRole('button', { name: 'Mute', exact: true })
            .focus();
        await page.keyboard.press('Enter');
        const menu = page.getByRole('menu');
        await expect(menu).toContainText('A muted issue sends no alert.');
        await expectMenuAxeClean(page);
        // The arrow keys move through the items.
        for (let step = 0; step < 3; step++) {
            await page.keyboard.press('ArrowDown');
        }
        await expect(
            menu.getByRole('menuitem', { name: 'Until a date…' }),
        ).toBeFocused();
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
        await expect(badge(page, 'Muted')).toBeVisible();
        const unmute = actions(page).getByRole('button', {
            name: 'Unmute',
            exact: true,
        });
        await expect(unmute).toBeFocused();

        await unmute.click();
        await expect(badge(page, 'Unresolved')).toBeVisible();
        await expect(
            actions(page).getByRole('button', { name: 'Resolve', exact: true }),
        ).toBeFocused();
    });

    test('assigns the issue with a visible label, then Undo removes the assignee', async ({
        page,
    }) => {
        changedIssue = await openUnresolvedIssue(page);
        const owner = fixtures().users.owner.name;

        // QA-non-technical-3: the control has a visible label.
        const assign = actions(page).getByRole('button', { name: 'Assign' });
        await expect(assign).toHaveText('Assign');
        await assign.click();
        await page.getByRole('menuitemradio', { name: owner }).click();
        await expect(
            actions(page).getByRole('button', { name: `Assignee: ${owner}` }),
        ).toBeVisible();

        await clickUndo(page, 'Issue assigned.');
        await expect(assign).toBeVisible();
    });
});

test.describe('issue actions on a phone', () => {
    test.use({
        viewport: { width: 360, height: 740 },
        isMobile: true,
        hasTouch: true,
    });

    test('the action buttons are 44 px and the page does not scroll sideways', async ({
        page,
    }) => {
        await openUnresolvedIssue(page);

        // QA-mobile-2: each action is 44 px on a touch screen.
        for (const name of [
            'Resolve',
            'More resolve options',
            'Mute',
            'Assign',
        ]) {
            const box = await actions(page)
                .getByRole('button', { name, exact: true })
                .boundingBox();
            expect(box?.height, name).toBeGreaterThanOrEqual(44);
            expect(box?.width, name).toBeGreaterThanOrEqual(44);
        }

        expect(
            await page.evaluate(() => document.documentElement.scrollWidth),
        ).toBe(360);
    });
});
