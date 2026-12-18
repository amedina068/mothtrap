import { expect, test, type Page } from '@playwright/test';

import {
    createProject,
    deleteProject,
    fixtures,
    logIn,
    logInOnce,
    pageProps,
    sendJson,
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
            // A Mothtrap key name is an h3, and a legacy key name an h4.
            has: page.getByRole('heading', { name, exact: true }),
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

        // A new project has a server key and a browser key. The browser key
        // is public, so the page shows it.
        const item = keyItem(page, 'Browser key');
        const value = item.locator('code');
        const before = await value.textContent();
        expect(before).toMatch(/^mtp_[0-9a-f]{32}$/);
        const rotations: string[] = [];
        page.on('request', (request) => {
            if (
                request.method() === 'POST' &&
                request.url().endsWith('/rotate')
            ) {
                rotations.push(request.url());
            }
        });

        await item.getByRole('button', { name: 'Rotate Browser key' }).click();
        const dialog = page.getByRole('alertdialog', {
            name: 'Rotate the key Browser key?',
        });
        await expect(dialog).toContainText('The old key stops working');
        await expect(
            dialog.getByRole('button', { name: 'Cancel' }),
        ).toBeFocused();

        await dialog.getByRole('button', { name: 'Rotate the key' }).dblclick();
        await expect(dialog).toHaveCount(0);

        expect(rotations).toHaveLength(1);
        await expect(value).not.toHaveText(before ?? '');
        // The focus goes back to the Rotate button of the key.
        await expect(
            item.getByRole('button', { name: 'Rotate Browser key' }),
        ).toBeFocused();
    });

    test('a rotated server key shows one time', async ({ page }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        const project = await createProject(page, 'E2E keys server token');
        created.push(project);
        await openKeys(page, project);

        const name = 'Server key';
        await keyItem(page, name)
            .getByRole('button', { name: `Rotate ${name}` })
            .click();
        await page
            .getByRole('alertdialog', { name: `Rotate the key ${name}?` })
            .getByRole('button', { name: 'Rotate the key' })
            .click();

        const banner = page.getByRole('status').filter({
            hasText: `Copy the server key ${name} now.`,
        });
        await expect(banner).toBeVisible();
        const token = await banner.locator('code').textContent();
        expect(token).toMatch(/^mts_[0-9a-f]{32}$/);
        // The key card still shows the masked value only.
        await expect(keyItem(page, name).locator('code')).not.toHaveText(
            token ?? '',
        );

        await banner.getByRole('button', { name: 'Done' }).click();
        await expect(banner).toHaveCount(0);
        // Done removes itself, so the focus goes to the page h1.
        await expect(
            page.getByRole('heading', { level: 1, name: 'Client keys' }),
        ).toBeFocused();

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

        const item = keyItem(page, 'Browser key');
        await item.getByRole('button', { name: 'Disable Browser key' }).click();
        await expect(item.getByText('Disabled', { exact: true })).toBeVisible();
        await expect(
            item.getByRole('button', { name: 'Enable Browser key' }),
        ).toBeFocused();

        await item.getByRole('button', { name: 'Enable Browser key' }).click();
        await expect(item.getByText('Active', { exact: true })).toBeVisible();
    });

    test('a failed rotate keeps the dialog open, and a second confirm sends it again', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        const project = await createProject(page, 'E2E keys failed rotate');
        created.push(project);
        await openKeys(page, project);

        let rotations = 0;
        await page.route('**/rotate', (route) => {
            rotations += 1;

            return rotations === 1
                ? route.fulfill({ status: 500, body: 'error' })
                : route.continue();
        });

        const item = keyItem(page, 'Browser key');
        const before = await item.locator('code').textContent();
        await item.getByRole('button', { name: 'Rotate Browser key' }).click();
        const dialog = page.getByRole('alertdialog', {
            name: 'Rotate the key Browser key?',
        });
        const confirm = dialog.getByRole('button', { name: 'Rotate the key' });
        await confirm.click();
        await expect(page.getByText('The server had an error.')).toBeVisible();
        await expect(dialog).toBeVisible();
        await expect(confirm).not.toHaveAttribute('aria-busy');

        await confirm.click();
        await expect(dialog).toHaveCount(0);
        expect(rotations).toBe(2);
        await expect(item.locator('code')).not.toHaveText(before ?? '');
    });

    test('a long key name with no spaces does not scroll the page sideways', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        const project = await createProject(page, 'E2E keys long name');
        created.push(project);
        await openKeys(page, project);

        const { keys } = await pageProps<{
            keys: { id: number; name: string }[];
        }>(page);
        const key = keys.find((candidate) => candidate.name === 'Browser key');
        const name = `E2E${'x'.repeat(97)}`;
        const renamed = await sendJson(
            page,
            'PATCH',
            `/projects/${project.id}/keys/${key?.id}`,
            { name },
        );
        expect(renamed.status()).toBe(302);

        await page.setViewportSize({ width: 360, height: 740 });
        await openKeys(page, project);
        expect(
            await page.evaluate(() => document.documentElement.scrollWidth),
        ).toBe(360);
        // The browser key comes after the server key, so it can be below
        // the fold. Scroll to it: the test is about the width.
        const copy = keyItem(page, name).getByRole('button', {
            name: `Copy the key ${name}`,
        });
        await copy.scrollIntoViewIfNeeded();
        await expect(copy).toBeInViewport();
    });
});

test.describe('reveal a server token', () => {
    test('Reveal asks for the password, then shows the token one time', async ({
        page,
    }) => {
        test.slow();
        // A new login, not the saved session: this session has no recent
        // password confirmation, so the server asks for the password.
        await logIn(page, fixtures().users.owner);
        const project = fixtures().projects[0];
        await openKeys(page, project);

        const name = 'Server token';
        const reveal = () =>
            keyItem(page, name)
                .getByRole('button', { name: `Reveal ${name}` })
                .click();
        const banner = page.getByRole('status').filter({
            hasText: `Copy the server token ${name} now.`,
        });

        await reveal();
        await expect(
            page.getByRole('heading', {
                level: 1,
                name: 'Confirm your password',
            }),
        ).toBeVisible();
        await page
            .getByLabel('Password', { exact: true })
            .fill(fixtures().password);
        await page
            .getByRole('button', { name: 'Confirm the password' })
            .click();

        // Fortify sends the user back to the keys page. The first Reveal
        // did not run, so the user clicks it again.
        await expect(
            page.getByRole('heading', { level: 1, name: 'Client keys' }),
        ).toBeVisible();
        await expect(page).toHaveURL(
            new RegExp(`/projects/${project.id}/keys$`),
        );
        await expect(banner).toHaveCount(0);

        await reveal();
        await expect(banner).toBeVisible();
        const token = (await banner.locator('code').textContent()) ?? '';
        expect(token).toMatch(/^[A-Za-z0-9]{32,}$/);

        await page.reload();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Client keys' }),
        ).toBeVisible();
        expect(await page.content()).not.toContain(token);
    });
});
