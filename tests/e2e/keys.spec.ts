import { expect, test, type Page } from '@playwright/test';

import {
    createProject,
    deleteProject,
    fixtures,
    logInOnce,
    type E2eProject,
} from './fixtures';

/** Waits for the page h1 before any other step (B-025). */
async function openKeys(page: Page, project: E2eProject): Promise<void> {
    await page.goto(`/projects/${project.id}/keys`);
    await expect(
        page.getByRole('heading', { level: 1, name: 'Client keys' }),
    ).toBeVisible();
}

function keyItem(page: Page, name: string) {
    return page
        .getByRole('main')
        .getByRole('listitem')
        .filter({
            has: page.getByRole('heading', { level: 3, name, exact: true }),
        });
}

test.describe('rotate a project key', () => {
    // The projects that a test makes. afterEach deletes them, also after a
    // timeout of the test (B-037).
    const created: E2eProject[] = [];

    test.afterEach(async ({ page }) => {
        for (const project of created.splice(0)) {
            await deleteProject(page, project);
        }
    });

    test('a double click on Rotate the key sends one request', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        const project = await createProject(page, 'E2E keys rotate');
        created.push(project);
        await openKeys(page, project);

        const item = keyItem(page, 'Default');
        const dsn = item.locator('code');
        const before = await dsn.textContent();
        expect(before).toContain('@');
        const rotations: string[] = [];
        page.on('request', (request) => {
            if (
                request.method() === 'POST' &&
                request.url().endsWith('/rotate')
            ) {
                rotations.push(request.url());
            }
        });

        await item.getByRole('button', { name: 'Rotate Default' }).click();
        const dialog = page.getByRole('alertdialog', {
            name: 'Rotate the key Default?',
        });
        await expect(dialog).toContainText('The old DSN stops working');
        await expect(
            dialog.getByRole('button', { name: 'Cancel' }),
        ).toBeFocused();

        await dialog.getByRole('button', { name: 'Rotate the key' }).dblclick();
        await expect(dialog).toHaveCount(0);

        expect(rotations).toHaveLength(1);
        await expect(dsn).not.toHaveText(before ?? '');
        // The focus goes back to the Rotate button of the key.
        await expect(
            item.getByRole('button', { name: 'Rotate Default' }),
        ).toBeFocused();
    });

    test('a rotated server token shows one time', async ({ page }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        const project = await createProject(page, 'E2E keys server token');
        created.push(project);
        await openKeys(page, project);

        const name = 'Default server token';
        await keyItem(page, name)
            .getByRole('button', { name: `Rotate ${name}` })
            .click();
        await page
            .getByRole('alertdialog', { name: `Rotate the key ${name}?` })
            .getByRole('button', { name: 'Rotate the key' })
            .click();

        const banner = page.getByRole('status').filter({
            hasText: `Copy the server token ${name} now.`,
        });
        await expect(banner).toBeVisible();
        const token = await banner.locator('code').textContent();
        expect(token).toMatch(/^[A-Za-z0-9]{32,}$/);
        // The key card still shows the masked value only.
        await expect(keyItem(page, name).locator('code')).not.toHaveText(
            token ?? '',
        );

        await banner.getByRole('button', { name: 'Done' }).click();
        await expect(banner).toHaveCount(0);

        await page.reload();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Client keys' }),
        ).toBeVisible();
        expect(await page.content()).not.toContain(token ?? '');
    });

    test('Disable turns a key off, and Enable turns it on', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        const project = await createProject(page, 'E2E keys disable');
        created.push(project);
        await openKeys(page, project);

        const item = keyItem(page, 'Default');
        await item.getByRole('button', { name: 'Disable Default' }).click();
        await expect(item.getByText('Disabled', { exact: true })).toBeVisible();
        await expect(
            item.getByRole('button', { name: 'Enable Default' }),
        ).toBeFocused();

        await item.getByRole('button', { name: 'Enable Default' }).click();
        await expect(item.getByText('Active', { exact: true })).toBeVisible();
    });
});
