import { expect, test, type Page } from '@playwright/test';

import { expectNoAxeViolations, fixtures, logInOnce } from '../fixtures';

/** Opens the token page. It confirms the password when the app asks. */
async function goToTokens(page: Page): Promise<void> {
    await page.goto('/settings/tokens');

    if (page.url().endsWith('/user/confirm-password')) {
        await page
            .getByLabel('Password', { exact: true })
            .fill(fixtures().password);
        await page
            .getByRole('button', { name: 'Confirm the password' })
            .click();
        await expect(page).toHaveURL(/\/settings\/tokens$/);
    }

    await expect(
        page.getByRole('heading', { level: 1, name: 'API tokens' }),
    ).toBeVisible();
}

test('creates an API token, shows it one time and revokes it', async ({
    page,
}) => {
    await logInOnce(page, fixtures().users.member);
    await goToTokens(page);
    await expect(page).toHaveTitle('API tokens - Mothtrap');

    await page.getByLabel('Name').fill('e2e-cli');
    await page.getByRole('button', { name: 'Create token' }).click();

    const banner = page.getByRole('status').filter({
        hasText: 'Copy the token e2e-cli now.',
    });
    const value = (await banner.locator('code').textContent()) ?? '';
    expect(value).toMatch(/^\d+\|[A-Za-z0-9]{48}$/);

    const me = await page.request.get('/api/v1/me', {
        headers: { authorization: `Bearer ${value}` },
    });
    expect(me.status()).toBe(200);
    await expectNoAxeViolations(page);

    // A reload shows the token in the list, but never its value.
    await page.reload();
    await expect(
        page.getByRole('heading', { level: 3, name: 'e2e-cli' }),
    ).toBeVisible();
    await expect(page.getByText(value)).toHaveCount(0);

    await page.getByRole('button', { name: 'Revoke token e2e-cli' }).click();
    await page
        .getByRole('alertdialog')
        .getByRole('button', { name: 'Revoke token' })
        .click();
    await expect(page.getByText('Token revoked.')).toBeVisible();
    await expect(
        page.getByRole('heading', { level: 3, name: 'e2e-cli' }),
    ).toHaveCount(0);

    const revoked = await page.request.get('/api/v1/me', {
        headers: { authorization: `Bearer ${value}` },
    });
    expect(revoked.status()).toBe(401);
});
