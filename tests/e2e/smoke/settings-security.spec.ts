import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

import {
    AXE_TAGS,
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    jsonHeaders,
    keepSession,
    logInOnce,
    totp,
    type E2eUser,
} from '../fixtures';

/** Opens the security page. It confirms the password when the app asks. */
async function goToSecurity(page: Page): Promise<void> {
    await page.goto('/settings/security');

    if (page.url().endsWith('/user/confirm-password')) {
        await page
            .getByLabel('Password', { exact: true })
            .fill(fixtures().password);
        await page
            .getByRole('button', { name: 'Confirm the password' })
            .click();
        await expect(page).toHaveURL(/\/settings\/security$/);
    }

    await expect(
        page.getByRole('heading', { level: 1, name: 'Security' }),
    ).toBeVisible();
}

async function openSecurity(page: Page, user: E2eUser): Promise<void> {
    await logInOnce(page, user);
    await goToSecurity(page);
}

/** axe on the open dialog only. Radix hides the page behind it. */
async function expectDialogAxeClean(page: Page): Promise<void> {
    const results = await new AxeBuilder({ page })
        .withTags(AXE_TAGS)
        .include('[role="dialog"]')
        .analyze();

    expect(results.violations.map((violation) => violation.id)).toEqual([]);
}

test.describe('security settings', () => {
    test('changes the password, and a wrong current password moves the focus to the field', async ({
        page,
    }) => {
        const { password, users } = fixtures();

        await openSecurity(page, users.owner);
        await expect(page).toHaveTitle('Security - rustybar');
        await expect(page.locator('body')).not.toContainText(
            /passkey|secure area/i,
        );
        await checkEveryViewport(page, 'settings-security');

        const current = page.getByLabel('Current password');
        await current.fill('not-the-password');
        await page.getByLabel('New password', { exact: true }).fill(password);
        await page.getByLabel('Confirm the new password').fill(password);
        await page.getByRole('button', { name: 'Change the password' }).click();
        await expect(page.locator('form [role="alert"]')).toHaveText(
            /password is incorrect/,
        );
        await expect(current).toBeFocused();

        // The same password again, so the other tests can still log in.
        await current.fill(password);
        await page.getByLabel('New password', { exact: true }).fill(password);
        await page.getByLabel('Confirm the new password').fill(password);
        await page.getByRole('button', { name: 'Change the password' }).click();
        await expect(page.getByText('Password updated.')).toBeVisible();
        await expect(current).toHaveValue('');
        // The change started a new session. The other tests reuse it.
        await keepSession(page, users.owner);
    });

    test.describe('two-factor authentication', () => {
        // Turn it off again, also when the test fails (B-037). The test
        // clears the cookies, but the saved session of logInOnce is still
        // valid on the server.
        test.afterEach(async ({ page }) => {
            const { password, users } = fixtures();

            await page.context().clearCookies();
            await logInOnce(page, users.noProjects);
            const headers = await jsonHeaders(page);
            await page.request.post('/user/confirm-password', {
                headers,
                data: { password },
                maxRedirects: 0,
            });
            const response = await page.request.delete(
                '/user/two-factor-authentication',
                { headers, maxRedirects: 0 },
            );

            expect(response.status(), 'turn off two-factor').toBeLessThan(300);
        });

        test('turns on, shows the recovery codes one time, logs in with a new code and turns off', async ({
            page,
        }) => {
            test.slow();
            const { password, users } = fixtures();
            await openSecurity(page, users.noProjects);
            await expect(
                page.getByText('Two-factor authentication is off.'),
            ).toBeVisible();

            await page
                .getByRole('button', {
                    name: 'Turn on two-factor authentication',
                })
                .click();
            const dialog = page.getByRole('dialog');
            await expect(dialog).toContainText('Google Authenticator');
            await expect(
                dialog.getByRole('img', {
                    name: 'QR code for the authenticator app',
                }),
            ).toBeVisible();
            const key = (await dialog.locator('code').textContent()) ?? '';
            expect(key).toMatch(/^[A-Z2-7]{16,}$/);
            await expect(
                dialog.getByRole('link', {
                    name: /Read a guide to two-factor authentication/,
                }),
            ).toHaveAttribute('target', '_blank');

            // Cancel, then start again: the same setup comes back.
            await dialog.getByRole('button', { name: 'Cancel' }).click();
            await expect(dialog).toBeHidden();
            await page
                .getByRole('button', {
                    name: 'Turn on two-factor authentication',
                })
                .click();
            await expect(dialog.locator('code')).toHaveText(key);

            await page.setViewportSize({ width: 360, height: 800 });
            await expectDialogAxeClean(page);
            await page.setViewportSize({ width: 1280, height: 800 });

            await dialog
                .getByRole('button', { name: 'Enter the code' })
                .click();
            const code = dialog.getByLabel('6-digit code');
            await expect(code).toBeFocused();
            const wrong = String(
                (Number(totp(key)) + 500_000) % 1_000_000,
            ).padStart(6, '0');
            await code.fill(wrong);
            await dialog
                .getByRole('button', { name: 'Confirm the code' })
                .click();
            await expect(code).toHaveAttribute('aria-invalid', 'true');
            await expect(code).toBeFocused();

            await code.fill(totp(key));
            await dialog
                .getByRole('button', { name: 'Confirm the code' })
                .click();
            await expect(
                dialog.getByRole('heading', {
                    name: 'Save your recovery codes',
                }),
            ).toBeVisible();
            const codes = dialog.getByRole('list', { name: 'Recovery codes' });
            await expect(codes.getByRole('listitem')).toHaveCount(8);
            const first =
                (await codes.getByRole('listitem').first().textContent()) ?? '';
            await expectDialogAxeClean(page);

            await dialog
                .getByRole('button', { name: 'I saved the codes' })
                .click();
            await expect(dialog).toBeHidden();
            await expect(page.getByText(first)).toHaveCount(0);
            await expect(
                page.getByText('Two-factor authentication is on.'),
            ).toBeVisible();

            // A reload shows no secret.
            await page.reload();
            await expect(
                page.getByRole('heading', { level: 1, name: 'Security' }),
            ).toBeVisible();
            await expect(page.getByText(first)).toHaveCount(0);
            await expect(page.getByText(key)).toHaveCount(0);
            await expectNoAxeViolations(page);

            await page
                .getByRole('button', { name: 'Make new recovery codes' })
                .click();
            await page
                .getByRole('alertdialog')
                .getByRole('button', { name: 'Make new recovery codes' })
                .click();
            await expect(
                dialog.getByRole('heading', {
                    name: 'Save your new recovery codes',
                }),
            ).toBeVisible();
            await expect(codes.getByRole('listitem')).toHaveCount(8);
            await expect(codes).not.toContainText(first);
            const kept =
                (await codes.getByRole('listitem').first().textContent()) ?? '';
            await dialog
                .getByRole('button', { name: 'I saved the codes' })
                .click();
            await expect(dialog).toBeHidden();

            // A new login asks for the second step, and a new recovery
            // code passes it.
            await page.context().clearCookies();
            await page.goto('/login');
            await page.getByLabel('Email address').fill(users.noProjects.email);
            await page.getByLabel('Password', { exact: true }).fill(password);
            await page.getByRole('button', { name: 'Log in' }).click();
            await expect(page).toHaveURL(/\/two-factor-challenge$/);
            await page
                .getByRole('button', { name: 'Use a recovery code' })
                .click();
            await page.getByLabel('Recovery code').fill(kept);
            await page.getByRole('button', { name: 'Continue' }).click();
            await expect(page.getByRole('banner')).toBeVisible({
                timeout: 15_000,
            });

            await goToSecurity(page);

            await page
                .getByRole('button', {
                    name: 'Turn off two-factor authentication',
                })
                .click();
            const confirm = page.getByRole('alertdialog');
            await expect(
                confirm.getByRole('button', { name: 'Cancel' }),
            ).toBeFocused();
            await confirm
                .getByRole('button', {
                    name: 'Turn off two-factor authentication',
                })
                .click();
            await expect(
                page.getByText('Two-factor authentication is off.'),
            ).toBeVisible();
            await expect(
                page.getByRole('heading', {
                    name: 'Two-factor authentication',
                }),
            ).toBeFocused();
        });
    });
});
