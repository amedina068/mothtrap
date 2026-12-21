import { expect, test, type Page } from '@playwright/test';

import { checkEveryViewport, fixtures, logInOnce } from '../fixtures';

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
            has: page.getByRole('heading', { name, exact: true }),
        });
}

test.describe('project keys page', () => {
    test('lists the Mothtrap keys and masks the server key', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        await openKeys(page);

        await expect(page).toHaveTitle(
            `Keys - ${fixtures().projects[0].name} - Mothtrap`,
        );
        // The server key shows its hint, and the browser key is public.
        const main = page.getByRole('main');
        await expect(
            main.getByRole('heading', { level: 2, name: 'Mothtrap keys' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Copy the Mothtrap URL' }),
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
        ).toHaveCount(0);
        await expect(main.getByText(/Sentry|Rollbar/)).toHaveCount(0);

        await checkEveryViewport(page, 'project-keys');
    });

    test('a member sees the keys with no actions and a sentence', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.member);
        await openKeys(page);

        await expect(
            page.getByText(
                'Only an owner or an admin can edit, rotate or disable a key.',
            ),
        ).toBeVisible();
        await expect(
            keyItem(page, 'Server key').getByText(
                'Only an owner or an admin can rotate it.',
                { exact: false },
            ),
        ).toBeVisible();
        await expect(
            page
                .getByRole('main')
                .getByRole('button', { name: /Rotate|Disable/ }),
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
        const item = keyItem(page, 'Server key');
        const rotate = await item
            .getByRole('button', { name: 'Rotate Server key' })
            .boundingBox();
        const disable = await item
            .getByRole('button', { name: 'Disable Server key' })
            .boundingBox();

        for (const box of [rotate, disable]) {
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
