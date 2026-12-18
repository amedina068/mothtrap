import { expect, test, type Page } from '@playwright/test';

import { checkEveryViewport, fixtures, logInOnce, sendJson } from '../fixtures';

/** Waits for the page h1 before any other step (B-025). */
async function openKeys(page: Page): Promise<void> {
    await page.goto(`/projects/${fixtures().projects[0].id}/keys`);
    await expect(
        page.getByRole('heading', { level: 1, name: 'Client keys' }),
    ).toBeVisible();
}

function keyItem(page: Page, name: string) {
    return page
        .getByRole('main')
        .getByRole('listitem')
        .filter({
            // A rustybar key name is an h3, and a legacy key name an h4.
            has: page.getByRole('heading', { name, exact: true }),
        });
}

test.describe('project keys page', () => {
    test('lists the keys, explains them, and masks the server token', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        await openKeys(page);

        await expect(page).toHaveTitle(
            `Keys - ${fixtures().projects[0].name} - rustybar`,
        );
        // QA-non-technical-6: the page explains the DSN and both scopes.
        const main = page.getByRole('main');
        await expect(
            main.getByText(/A DSN \(Data Source Name\)/),
        ).toBeVisible();
        await expect(
            main.getByRole('term').filter({ hasText: 'post_server_item' }),
        ).toBeVisible();
        await expect(
            main.getByRole('term').filter({ hasText: 'post_client_item' }),
        ).toBeVisible();

        await expect(
            main.getByRole('button', { name: 'Copy the Rollbar endpoint' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Copy the Rollbar item URL' }),
        ).toBeVisible();
        await expect(main.getByText('(the SDK adds item/)')).toBeVisible();

        const sentry = keyItem(page, 'Default');
        await expect(sentry.getByText(/Last used/)).toBeVisible();
        await expect(
            sentry.getByRole('button', { name: 'Copy the DSN of Default' }),
        ).toBeVisible();
        await expect(
            keyItem(page, 'Browser token').getByRole('button', {
                name: 'Copy the token Browser token',
            }),
        ).toBeVisible();

        // The server token has no copy button and shows a masked value.
        const server = keyItem(page, 'Server token');
        await expect(server.getByRole('button', { name: /^Copy/ })).toHaveCount(
            0,
        );
        await expect(
            server.getByRole('button', { name: 'Reveal Server token' }),
        ).toBeVisible();

        // The rustybar keys come first. The server key shows its hint, and
        // the browser key is public. The Sentry and Rollbar keys are legacy
        // keys.
        await expect(
            main.getByRole('heading', { level: 2, name: 'rustybar keys' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Copy the rustybar URL' }),
        ).toBeVisible();
        // The database holds only the digest of the server key: the page
        // shows its hint and has no Reveal button.
        const serverKey = keyItem(page, 'Server key');
        await expect(serverKey.locator('code')).toHaveText(
            /^mts_•{28}[0-9a-f]{4}$/,
        );
        await expect(
            serverKey.getByText('Rotate this key to see a new value.', {
                exact: false,
            }),
        ).toBeVisible();
        await expect(
            serverKey.getByRole('button', { name: /^Reveal/ }),
        ).toHaveCount(0);
        await expect(
            keyItem(page, 'Browser key').getByRole('button', {
                name: 'Copy the key Browser key',
            }),
        ).toBeVisible();
        await expect(
            main.getByRole('heading', { level: 2, name: 'Legacy keys' }),
        ).toBeVisible();
        await expect(
            main.getByText(/The Sentry and Rollbar SDKs are deprecated/),
        ).toBeVisible();

        await checkEveryViewport(page, 'project-keys');
    });

    test('Reveal shows the server token one time after the password', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await openKeys(page);

        const confirmed = await sendJson(
            page,
            'POST',
            '/user/confirm-password',
            {
                password: fixtures().password,
            },
        );
        expect(confirmed.status()).toBeLessThan(300);

        await keyItem(page, 'Server token')
            .getByRole('button', { name: 'Reveal Server token' })
            .click();
        const banner = page.getByRole('status').filter({
            hasText: 'Copy the server token Server token now.',
        });
        await expect(banner).toBeVisible();
        await expect(
            banner.getByRole('button', { name: 'Copy the server token' }),
        ).toBeVisible();
        const token = (await banner.locator('code').textContent()) ?? '';
        expect(token).toMatch(/^[A-Za-z0-9]{32,}$/);

        await openKeys(page);
        expect(await page.content()).not.toContain(token);
    });

    test('a member sees the keys with no actions and a sentence', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.member);
        await openKeys(page);

        await expect(
            page.getByText(
                'Only an owner or an admin can add, edit, rotate or disable a key.',
            ),
        ).toBeVisible();
        await expect(
            keyItem(page, 'Server token').getByText(
                'Only an owner or an admin can see this server token.',
            ),
        ).toBeVisible();
        await expect(
            page
                .getByRole('main')
                .getByRole('button', { name: /Rotate|Disable|Reveal/ }),
        ).toHaveCount(0);
    });
});

test.describe('project keys on a touch screen', () => {
    test.use({ hasTouch: true, isMobile: true });

    test('the key buttons are 44 px high and 8 px apart', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.setViewportSize({ width: 360, height: 740 });
        await openKeys(page);

        // QA-mobile-2: Disable is at least 44 px and 8 px away from Rotate.
        const item = keyItem(page, 'Default');
        const rotate = await item
            .getByRole('button', { name: 'Rotate Default' })
            .boundingBox();
        const disable = await item
            .getByRole('button', { name: 'Disable Default' })
            .boundingBox();
        const reveal = await keyItem(page, 'Server token')
            .getByRole('button', { name: 'Reveal Server token' })
            .boundingBox();

        for (const box of [rotate, disable, reveal]) {
            expect(box?.height).toBeGreaterThanOrEqual(44);
        }

        if (!rotate || !disable) {
            throw new Error('The key buttons are not on the page.');
        }

        const sameRow = Math.abs(rotate.y - disable.y) < 1;
        const gap = sameRow
            ? disable.x - (rotate.x + rotate.width)
            : disable.y - (rotate.y + rotate.height);
        expect(gap).toBeGreaterThanOrEqual(8);
    });
});
