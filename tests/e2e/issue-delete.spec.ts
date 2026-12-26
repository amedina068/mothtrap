import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectMenuAxeClean,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from './fixtures';

/**
 * The delete of issues. These tests delete demo issues of "Checkout web",
 * because no other spec reads them. Each run seeds the database again.
 */
function projectPath(): string {
    const project = fixtures().projects.find(
        ({ name }) => name === 'Checkout web',
    );

    if (!project) {
        throw new Error('The e2e seed has no Checkout web project.');
    }

    return `/projects/${project.id}`;
}

function issueLinks(page: Page) {
    return page.getByRole('main').locator('a[href*="/issues/"]');
}

async function openList(page: Page): Promise<void> {
    await page.goto(`${projectPath()}/issues`);
    await expect(issueLinks(page).first()).toBeVisible();
}

test.describe('delete an issue', () => {
    test('asks first, deletes, discards, and stops the discard', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        await openList(page);
        await issueLinks(page).first().click();
        const heading = page.getByRole('heading', { level: 1 });
        await expect(
            page.getByRole('group', { name: 'Issue actions' }),
        ).toBeVisible();
        const title = (await heading.textContent()) ?? '';
        const issueUrl = page.url();
        const open = page
            .getByRole('group', { name: 'Issue actions' })
            .getByRole('button', { name: 'Delete' });

        // Cancel has the focus, and it changes nothing.
        await open.click();
        await expectMenuAxeClean(page);
        await page.getByRole('menuitem', { name: /^Delete…/ }).click();
        const first = page.getByRole('alertdialog', {
            name: /^Delete the issue \S+\?$/,
        });
        await expect(first).toContainText('go away');
        const cancel = first.getByRole('button', { name: 'Cancel' });
        await expect(cancel).toBeFocused();
        await cancel.click();
        await expect(open).toBeFocused();

        await open.click();
        await page
            .getByRole('menuitem', { name: /^Delete and discard…/ })
            .click();
        const dialog = page.getByRole('alertdialog');
        await expect(dialog).toContainText('does not store them');
        await checkEveryViewport(page, 'issue-delete-dialog');
        await dialog
            .getByRole('button', { name: 'Delete and discard' })
            .click();

        await expect(
            page.getByText('Issue deleted. Mothtrap discards its next events.'),
        ).toBeVisible();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Issues' }),
        ).toBeVisible();
        expect((await page.request.get(issueUrl)).status()).toBe(404);

        // The project settings have the list and the button to undo.
        await page.goto(`${projectPath()}/settings`);
        await page
            .getByRole('link', { name: 'View the discarded errors' })
            .click();
        const list = page.getByRole('heading', {
            level: 1,
            name: 'Discarded errors',
        });
        await expect(list).toBeVisible();
        const row = page
            .getByRole('main')
            .getByRole('listitem')
            .filter({ hasText: title });
        await expect(row).toContainText('0 events discarded. Last one: none.');
        await expect(row).toContainText(
            `Discarded by ${fixtures().users.owner.name}`,
        );
        await checkEveryViewport(page, 'discarded-errors');

        await row.getByRole('button', { name: /^Stop the discard/ }).click();
        await expect(row).toHaveCount(0);
        await expect(list).toBeFocused();
        await expect(page.getByText('No discarded errors.')).toBeVisible();
        await expectNoAxeViolations(page);
    });

    test('goes back to the filtered list, and Back does not show the issue', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        const filtered = `${projectPath()}/issues?status=all&sort=first_seen`;
        await page.goto(filtered);
        const links = issueLinks(page);
        await expect(links.first()).toBeVisible();
        const href = (await links.first().getAttribute('href')) ?? '';
        const id = /issues\/(\d+)/.exec(href)?.[1] ?? '';
        const deleted = page
            .getByRole('main')
            .locator(`a[href*="/issues/${id}"]`);
        await links.first().click();
        const actions = page.getByRole('group', { name: 'Issue actions' });
        await expect(actions).toBeVisible();
        await actions.getByRole('button', { name: 'Delete' }).click();
        await page.getByRole('menuitem', { name: /^Delete…/ }).click();
        await page.getByRole('button', { name: 'Delete the issue' }).click();

        const heading = page.getByRole('heading', { level: 1, name: 'Issues' });
        await expect(heading).toBeVisible();
        await expect(page).toHaveURL(filtered);
        await expect(links.first()).toBeVisible();
        await expect(deleted).toHaveCount(0);

        // Back gives the list of the server, not the one in the history.
        await page.goBack();
        await expect(heading).toBeVisible();
        await expect(page).toHaveURL(filtered);
        await expect(links.first()).toBeVisible();
        await expect(deleted).toHaveCount(0);
        await expect(actions).toHaveCount(0);
    });

    test('deletes the selected issues of the list', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await openList(page);
        const boxes = page.getByRole('main').getByRole('checkbox');
        // The first one selects all the issues.
        await boxes.nth(1).check();
        await boxes.nth(2).check();
        const bar = page.getByRole('region', { name: 'Bulk actions' });
        await bar.getByRole('button', { name: 'Delete' }).click();
        await page.getByRole('menuitem', { name: /^Delete…/ }).click();
        const dialog = page.getByRole('alertdialog', {
            name: 'Delete 2 issues?',
        });
        await dialog.getByRole('button', { name: 'Delete the issues' }).click();

        await expect(page.getByText('2 issues deleted.')).toBeVisible();
        await expect(dialog).toHaveCount(0);
        await expect(bar).toHaveCount(0);
        // The focus goes to the next row, not to the start of the page.
        await expect(boxes.nth(1)).toBeFocused();
    });

    test('a member has no delete button', async ({ page }) => {
        await logInOnce(page, fixtures().users.member);
        await openList(page);
        await issueLinks(page).first().click();
        const actions = page.getByRole('group', { name: 'Issue actions' });

        await expect(
            actions.getByRole('button', { name: 'Resolve', exact: true }),
        ).toBeVisible();
        await expect(
            actions.getByRole('button', { name: 'Delete' }),
        ).toHaveCount(0);
    });
});
