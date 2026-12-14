import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logIn,
    logInOnce,
} from '../fixtures';

/** The sr-only alert of the form gets the errors of a failed submit. */
function formAlert(page: Page) {
    return page.locator('form [role="alert"]');
}

async function expectHeading(page: Page, name: string): Promise<void> {
    await expect(
        page.getByRole('heading', { level: 1, name, exact: true }),
    ).toBeVisible();
}

test.describe('forgot password page', () => {
    test('sends the reset link, then shows the throttle error', async ({
        page,
    }, testInfo) => {
        const { users } = fixtures();
        // A user gets one link each 60 s, so a retry takes another user.
        const user = [users.member, users.noProjects][testInfo.retry];

        await page.goto('/login');
        await page.getByRole('link', { name: 'Forgot your password?' }).click();
        await expectHeading(page, 'Forgot password');
        await expect(
            page.getByRole('link', { name: 'log in' }),
        ).toHaveAttribute('href', /\/login$/);
        await checkEveryViewport(page, 'forgot-password');

        const email = page.getByLabel('Email address');
        await email.fill(user.email);
        await page.getByRole('button', { name: 'Send the reset link' }).click();
        await expect(page.getByRole('status')).toHaveText(
            /We have emailed your password reset link/,
        );

        await email.fill(user.email);
        await page.getByRole('button', { name: 'Send the reset link' }).click();
        await expect(formAlert(page)).toHaveText(/Please wait before retrying/);
        await expect(email).toBeFocused();
        await expect(email).toHaveAttribute('aria-invalid', 'true');
        await expectNoAxeViolations(page);
    });
});

test.describe('reset password page', () => {
    test('resets the password and shows the status on the login page', async ({
        page,
    }, testInfo) => {
        const { password, users } = fixtures();
        const user = users.resets[testInfo.retry];

        await page.goto(
            `/reset-password/${user.token}?email=${encodeURIComponent(user.email)}`,
        );
        await expectHeading(page, 'Reset password');
        await expect(page.getByLabel('Email address')).toHaveValue(user.email);
        await checkEveryViewport(page, 'reset-password');

        await page.getByLabel('Password', { exact: true }).fill(password);
        await page.getByLabel('Confirm password').fill(password);
        await page.getByRole('button', { name: 'Reset the password' }).click();

        await expect(page).toHaveURL(/\/login$/);
        await expect(page.getByRole('status')).toHaveText(
            /Your password has been reset/,
        );
        await expectNoAxeViolations(page);
    });

    test('puts a token error on the email field and moves the focus there', async ({
        page,
    }) => {
        const { password, users } = fixtures();

        // The owner has no reset token, so no token value is valid.
        await page.goto(
            `/reset-password/not-a-token?email=${encodeURIComponent(users.owner.email)}`,
        );
        await expectHeading(page, 'Reset password');
        await page.getByLabel('Password', { exact: true }).fill(password);
        await page.getByLabel('Confirm password').fill(password);
        await page.getByRole('button', { name: 'Reset the password' }).click();

        const email = page.getByLabel('Email address');
        await expect(formAlert(page)).toHaveText(
            /This password reset token is invalid/,
        );
        await expect(email).toBeFocused();
        await expect(email).toHaveAccessibleDescription(
            /This password reset token is invalid/,
        );
    });
});

test.describe('verify email page', () => {
    test('sends a new link and logs out', async ({ page }) => {
        const { password, users } = fixtures();

        // Not logIn: it waits for the app shell, and this user gets the
        // verify email page in its place.
        await page.goto('/login');
        await expectHeading(page, 'Log in');
        await page.getByLabel('Email address').fill(users.unverified.email);
        await page.getByLabel('Password', { exact: true }).fill(password);
        await page.getByRole('button', { name: 'Log in' }).click();

        await expect(page).toHaveURL(/\/email\/verify$/);
        await expectHeading(page, 'Verify your email address');
        await checkEveryViewport(page, 'verify-email');

        await page
            .getByRole('button', { name: 'Resend the verification email' })
            .click();
        await expect(page.getByRole('status')).toHaveText(
            'We sent a new verification link to your email address.',
        );

        await page.getByRole('button', { name: 'Log out' }).click();
        await expect(page).toHaveURL(/\/login$/);
    });
});

test.describe('confirm password page', () => {
    test('uses the rustybar voice, and a wrong password moves the focus to the field', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/user/confirm-password');

        await expectHeading(page, 'Confirm your password');
        await expect(page).toHaveTitle('Confirm your password - rustybar');
        await expect(
            page.getByRole('link', { name: 'rustybar' }),
        ).toBeVisible();
        await expect(page.locator('body')).not.toContainText(
            /secure area|passkey/i,
        );
        await checkEveryViewport(page, 'confirm-password');

        const field = page.getByLabel('Password', { exact: true });
        await field.fill('not-the-password');
        await page
            .getByRole('button', { name: 'Confirm the password' })
            .click();

        await expect(formAlert(page)).toHaveText(
            /The provided password was incorrect/,
        );
        await expect(field).toBeFocused();
        await expectNoAxeViolations(page);
    });

    test('a page behind the confirmation opens after the password', async ({
        page,
    }) => {
        const { password, users } = fixtures();

        // A fresh login has no recent confirmation.
        await logIn(page, users.noProjects);
        await page.goto('/settings/security');

        await expect(page).toHaveURL(/\/user\/confirm-password$/);
        await expectHeading(page, 'Confirm your password');
        await page.getByLabel('Password', { exact: true }).fill(password);
        await page
            .getByRole('button', { name: 'Confirm the password' })
            .click();

        await expect(page).toHaveURL(/\/settings\/security$/);
        await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    });
});
