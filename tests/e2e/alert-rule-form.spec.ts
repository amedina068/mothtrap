import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    createProject,
    deleteProject,
    fixtures,
    logInOnce,
    type E2eProject,
} from './fixtures';

function ruleCard(page: Page, name: string) {
    return page
        .getByRole('main')
        .getByRole('listitem')
        .filter({
            has: page.getByRole('heading', { level: 2, name, exact: true }),
        });
}

/**
 * Presses Forward and waits until Inertia renders the page from the history
 * entry. Inertia mounts the page again, so a mark on the h1 goes away.
 */
async function forwardToHistoryCopy(page: Page): Promise<void> {
    await page
        .getByRole('heading', { level: 1 })
        .evaluate((heading) => heading.setAttribute('data-before', ''));
    await page.goForward();
    await expect(page.locator('h1[data-before]')).toHaveCount(0);
}

test.describe('alert rule form', () => {
    // Kept at this level, so afterEach deletes the project also after a
    // timeout. A `finally` in the test body does not run after a timeout.
    let project: E2eProject | null = null;

    test.beforeEach(async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        project = await createProject(page, `Rule form e2e ${Date.now()}`);
    });

    test.afterEach(async ({ page }) => {
        if (project !== null) {
            await deleteProject(page, project);
            project = null;
        }
    });

    test('adds a rule for 10 events in 5 minutes, then edits it', async ({
        page,
    }) => {
        test.slow();
        await page.goto(`/projects/${project?.id}/alerts`);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Alert rules' }),
        ).toBeVisible();

        await page.getByRole('button', { name: 'New rule' }).click();
        const dialog = page.getByRole('dialog', { name: 'New alert rule' });
        await expect(dialog).toBeVisible();

        // An empty name shows the server error next to the input.
        await dialog.getByLabel('Send when').selectOption('threshold');
        await dialog.getByRole('button', { name: 'Save the rule' }).click();
        await expect(dialog.getByLabel('Name')).toHaveAttribute(
            'aria-invalid',
            'true',
        );
        await expect(
            dialog.getByText('The name field is required.'),
        ).toBeVisible();

        await dialog.getByLabel('Name').fill('Spikes');
        await dialog.getByLabel('Events').fill('10');
        await dialog.getByLabel('In minutes').fill('5');
        await checkEveryViewport(page, 'alert-rule-form');

        await dialog.getByRole('button', { name: 'Save the rule' }).click();
        await expect(dialog).toHaveCount(0);
        const spikes = ruleCard(page, 'Spikes');
        await expect(spikes).toContainText('10 events in 5 minutes');
        // The opener is still on the page, so it gets the focus back.
        await expect(
            page.getByRole('button', { name: 'New rule' }),
        ).toBeFocused();

        await spikes
            .getByRole('button', { name: 'Edit the rule Spikes' })
            .click();
        const edit = page.getByRole('dialog', { name: 'Edit Spikes' });
        await expect(edit.getByLabel('Events')).toHaveValue('10');
        await edit.getByLabel('Name').fill('Big spikes');
        await edit.getByLabel('Events').fill('20');
        await edit.getByRole('button', { name: 'Save the rule' }).click();
        await expect(edit).toHaveCount(0);
        await expect(ruleCard(page, 'Big spikes')).toContainText(
            '20 events in 5 minutes',
        );
        await expect(ruleCard(page, 'Spikes')).toHaveCount(0);
    });

    test('Back closes the form on a phone, and the page stays', async ({
        page,
    }) => {
        await page.setViewportSize({ width: 360, height: 740 });
        await page.goto(`/projects/${project?.id}/issues`);
        const alerts = `/projects/${project?.id}/alerts`;
        await page.goto(alerts);
        const heading = page.getByRole('heading', {
            level: 1,
            name: 'Alert rules',
        });
        await expect(heading).toBeVisible();

        await page.getByRole('button', { name: 'New rule' }).click();
        const dialog = page.getByRole('dialog', { name: 'New alert rule' });
        await dialog.getByLabel('Name').fill('Typed name');

        await page.goBack();
        await expect(dialog).toHaveCount(0);
        await expect(heading).toBeVisible();
        expect(new URL(page.url()).pathname).toBe(alerts);

        // Cancel removes the history entry of the form, so the next Back
        // leaves the page as usual.
        await page.getByRole('button', { name: 'New rule' }).click();
        await expect(dialog).toBeVisible();
        await dialog.getByRole('button', { name: 'Cancel' }).click();
        await expect(dialog).toHaveCount(0);
        await page.goBack();
        await expect(page).toHaveURL(
            new RegExp(`/projects/${project?.id}/issues$`),
        );

        // A save also removes the entry, and the history keeps the saved rule.
        await page.goForward();
        await expect(heading).toBeVisible();
        await page.getByRole('button', { name: 'New rule' }).click();
        await dialog.getByLabel('Name').fill('Saved rule');
        await dialog.getByRole('button', { name: 'Save the rule' }).click();
        await expect(dialog).toHaveCount(0);
        await expect(ruleCard(page, 'Saved rule')).toBeVisible();
        await page.goBack();
        await expect(page).toHaveURL(
            new RegExp(`/projects/${project?.id}/issues$`),
        );
        await page.goForward();
        await expect(ruleCard(page, 'Saved rule')).toBeVisible();
    });

    test('Forward after a save does not bring back a deleted rule', async ({
        page,
    }) => {
        await page.goto(`/projects/${project?.id}/alerts`);
        await page.getByRole('button', { name: 'New rule' }).click();
        const dialog = page.getByRole('dialog', { name: 'New alert rule' });
        await dialog.getByLabel('Name').fill('Short lived');
        await dialog.getByRole('button', { name: 'Save the rule' }).click();
        await expect(dialog).toHaveCount(0);
        await expect(ruleCard(page, 'Short lived')).toBeVisible();

        await page
            .getByRole('button', { name: 'Delete the rule Short lived' })
            .click();
        await page
            .getByRole('alertdialog')
            .getByRole('button', { name: 'Delete the rule' })
            .click();
        await expect(ruleCard(page, 'Short lived')).toHaveCount(0);

        // The closed form left an entry with the saved page ahead.
        await forwardToHistoryCopy(page);
        await expect(ruleCard(page, 'Short lived')).toHaveCount(0);
    });

    test('Forward after Back closed the form shows a paused rule as paused', async ({
        page,
    }) => {
        await page.goto(`/projects/${project?.id}/alerts`);
        await page.getByRole('button', { name: 'New rule' }).click();
        await expect(
            page.getByRole('dialog', { name: 'New alert rule' }),
        ).toBeVisible();
        await page.goBack();
        await expect(page.getByRole('dialog')).toHaveCount(0);

        await page
            .getByRole('button', { name: 'Pause the rule New issues' })
            .click();
        await expect(
            page.getByRole('button', { name: 'Resume the rule New issues' }),
        ).toBeVisible();

        await forwardToHistoryCopy(page);
        await expect(
            page.getByRole('button', { name: 'Resume the rule New issues' }),
        ).toBeVisible();
    });
});
