import { expect, test, type Page } from '@playwright/test';

import { checkEveryViewport, fixtures, totp } from './fixtures';

/** Logs in with the password of the two-factor user. */
async function startChallenge(page: Page): Promise<void> {
    const { password, users } = fixtures();

    await page.goto('/login');
    await page.getByLabel('Email address').fill(users.twoFactor.email);
    await page.getByLabel('Password', { exact: true }).fill(password);
    await page.getByRole('button', { name: 'Log in' }).click();

    await expect(page).toHaveURL(/\/two-factor-challenge$/);
    await expect(
        page.getByRole('heading', {
            level: 1,
            name: 'Two-factor authentication',
        }),
    ).toBeVisible();
}

/** The sr-only alert of the form gets the errors of a failed submit. */
function formAlert(page: Page) {
    return page.locator('form [role="alert"]');
}

test.describe('two-factor challenge', () => {
    test('a wrong code and a wrong recovery code show errors, then the code logs in', async ({
        page,
    }, testInfo) => {
        test.slow();
        const { secret } = fixtures().users.twoFactor;

        // Fortify refuses a code that was used once. A retry waits for the
        // next 30 second window.
        if (testInfo.retry > 0) {
            await page.waitForTimeout(30_000 - (Date.now() % 30_000) + 500);
        }

        await startChallenge(page);
        await expect(page).toHaveTitle('Two-factor authentication - rustybar');
        await checkEveryViewport(page, 'two-factor-challenge');

        const code = page.getByLabel('6-digit code');
        await expect(code).toHaveAttribute('autocomplete', 'one-time-code');
        const wrong = String(
            (Number(totp(secret)) + 500_000) % 1_000_000,
        ).padStart(6, '0');
        await code.fill(wrong);
        await page.getByRole('button', { name: 'Continue' }).click();
        await expect(formAlert(page)).toHaveText(/code was invalid/);
        await expect(code).toBeFocused();

        await page.getByRole('button', { name: 'Use a recovery code' }).click();
        const recovery = page.getByLabel('Recovery code');
        await expect(recovery).toBeFocused();
        await recovery.fill('not-a-recovery-code');
        await page.getByRole('button', { name: 'Continue' }).click();
        await expect(formAlert(page)).toHaveText(/recovery code was invalid/);
        await expect(recovery).toBeFocused();

        await page
            .getByRole('button', { name: 'Use the code from the app' })
            .click();
        await page.getByLabel('6-digit code').fill(totp(secret));
        await page.getByRole('button', { name: 'Continue' }).click();
        await expect(page.getByRole('banner')).toBeVisible({ timeout: 15_000 });
    });

    test('a login link of a two-factor user opens the challenge and logs in nobody (S-08)', async ({
        page,
    }, testInfo) => {
        const link = fixtures().users.twoFactor.loginLinks[testInfo.retry];

        await page.goto(link);
        await expect(page).toHaveURL(/\/two-factor-challenge$/);
        await expect(
            page.getByRole('heading', {
                level: 1,
                name: 'Two-factor authentication',
            }),
        ).toBeVisible();
        await expect(page.getByLabel('6-digit code')).toBeVisible();

        // No session yet: a page of the app sends the person to log in.
        await page.goto('/projects');
        await expect(page).toHaveURL(/\/login$/);
    });
});
