import { readFileSync } from 'node:fs';
import path from 'node:path';

import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    type E2eFixtures,
} from './fixtures';
import { provider, servers } from './servers';

test.use({ baseURL: servers.sso.url });

function seeded(): E2eFixtures {
    return JSON.parse(
        readFileSync(
            path.resolve('tests/e2e/.state/sso/fixtures.json'),
            'utf8',
        ),
    ) as E2eFixtures;
}

/** Answers the login page of the test provider. */
async function atProvider(page: Page, email: string): Promise<void> {
    await expect(page).toHaveURL(new RegExp(`^${provider.url}/authorize`));
    await page.getByLabel('Email').fill(email);
    await page.getByRole('button', { name: 'Log in' }).click();
}

async function logInWithSso(page: Page, email: string): Promise<void> {
    await page.goto('/login');
    await page
        .getByRole('link', { name: 'Log in with single sign-on' })
        .click();
    await atProvider(page, email);
}

async function logInWithPassword(page: Page, email: string): Promise<void> {
    await page.goto('/login');
    await page.getByRole('link', { name: 'Use a password' }).click();
    await page.getByLabel('Email address').fill(email);
    await page.getByLabel('Password', { exact: true }).fill(seeded().password);
    await page.getByRole('button', { name: 'Log in', exact: true }).click();
}

test.describe('single sign-on', () => {
    test('a member logs in, confirms with the provider and has no password', async ({
        page,
    }) => {
        test.slow();
        const { member, owner } = seeded().users;

        await page.goto('/login');
        await checkEveryViewport(page, 'sso-login');
        await logInWithSso(page, member.email);
        await expect(page).toHaveURL(/\/projects/);
        await expect(page.getByRole('banner')).toBeVisible();

        await page.goto('/settings/security');
        await expect(
            page.getByRole('heading', { name: 'Confirm that it is you' }),
        ).toBeVisible();
        await checkEveryViewport(page, 'sso-confirm');

        // Another person at the provider does not confirm.
        const confirm = page.getByRole('button', {
            name: 'Confirm with single sign-on',
        });
        await confirm.click();
        await expect(page.locator('#prompt')).toHaveText('login');
        await atProvider(page, owner.email);
        await expect(page).toHaveURL(
            /\/user\/confirm-password\?return=%2Fsettings%2Fsecurity$/,
        );
        await expect(
            page.getByText(
                'You used another account at the identity provider.',
            ),
        ).toBeVisible();
        await expectNoAxeViolations(page);

        await confirm.click();
        await atProvider(page, member.email);
        await expect(page).toHaveURL(/\/settings\/security$/);
        await expect(
            page.getByText('Mothtrap accepts no password for your account.'),
        ).toBeVisible();
        await expect(page.getByLabel('Current password')).toHaveCount(0);
        await checkEveryViewport(page, 'sso-security');
    });

    test('only the instance owner uses the password form', async ({ page }) => {
        test.slow();
        const { member, instanceOwner } = seeded().users;

        await logInWithPassword(page, member.email);
        await expect(
            page
                .getByText('Only the instance owner can use a password.')
                .first(),
        ).toBeVisible();
        await expect(page.getByLabel('Email address')).toHaveAttribute(
            'aria-invalid',
            'true',
        );
        await checkEveryViewport(page, 'sso-password');

        await logInWithPassword(page, instanceOwner.email);
        await expect(page.getByRole('banner')).toBeVisible();

        // The owner confirms with the password or with the provider.
        await page.goto('/settings/security');
        await expect(page.getByLabel('Password')).toBeVisible();
        await checkEveryViewport(page, 'sso-confirm-owner');
    });

    test('a refused login says why', async ({ page }) => {
        test.slow();

        await logInWithSso(page, 'eve@evil.example.org');
        await expect(
            page.getByRole('heading', { name: 'You have no access' }),
        ).toBeVisible();
        await expect(
            page.getByText('Ask an admin of Example Inc for an invitation.'),
        ).toBeVisible();
        await checkEveryViewport(page, 'sso-no-access');

        const other = page.getByRole('link', {
            name: 'Log in with another account',
        });
        await other.click();
        await expect(page.locator('#prompt')).toHaveText('login');
        await atProvider(page, 'unverified@allowed.example.com');
        await expect(
            page.getByRole('heading', { name: 'Your email is not verified' }),
        ).toBeVisible();

        await other.click();
        await page.getByRole('button', { name: 'Cancel' }).click();
        await expect(
            page.getByRole('heading', { name: 'You did not log in' }),
        ).toBeVisible();
        await expect(
            page.getByRole('link', { name: 'Try again' }),
        ).toBeVisible();
    });

    test('an invited person joins with the button', async ({
        page,
        browser,
    }) => {
        test.slow();
        const email = `ivy-${Date.now()}@example.org`;

        await logInWithSso(page, seeded().users.owner.email);
        await expect(page.getByRole('banner')).toBeVisible();
        await page.goto('/members');
        const form = page.getByRole('form', { name: 'Invite a person' });
        await form.getByLabel('Email address').fill(email);
        await form.getByRole('button', { name: 'Make a link' }).click();
        const link = await page
            .getByRole('status')
            .filter({ hasText: `Send this link to ${email}` })
            .getByText(/\/invitations\/[\w-]{20,}$/)
            .innerText();

        const context = await browser.newContext({ baseURL: servers.sso.url });
        const guest = await context.newPage();
        await guest.goto(link);
        await expect(guest.getByLabel('Password')).toHaveCount(0);
        await checkEveryViewport(guest, 'sso-invitation');
        await guest
            .getByRole('button', { name: 'Log in with single sign-on' })
            .click();

        // The wrong account first. The next try keeps the invitation.
        await atProvider(guest, `not-${email}`);
        await expect(
            guest.getByRole('heading', {
                name: 'This invitation is for another email address',
            }),
        ).toBeVisible();
        await checkEveryViewport(guest, 'sso-other-invitation');
        await guest
            .getByRole('link', { name: 'Log in with another account' })
            .click();
        await atProvider(guest, email);
        await expect(guest).toHaveURL(/\/projects$/);
        await expect(guest.getByText('You joined Example Inc.')).toBeVisible();
        await context.close();
    });

    test('a person of an allowed domain gets an account and can delete it', async ({
        page,
    }) => {
        test.slow();
        const email = `dora-${Date.now()}@allowed.example.com`;

        await logInWithSso(page, email);
        await expect(page.getByRole('banner')).toBeVisible();

        await page.goto('/settings/profile');
        await expect(page.getByLabel('Email address')).toHaveCount(0);
        await expect(
            page.getByText('you cannot change the email address here'),
        ).toBeVisible();
        await checkEveryViewport(page, 'sso-profile');
        const open = page.getByRole('button', { name: 'Delete my account' });
        await open.click();
        const dialog = page.getByRole('alertdialog');
        await expectNoAxeViolations(page);
        await dialog.getByRole('button', { name: 'Delete my account' }).click();
        await page
            .getByRole('button', { name: 'Confirm with single sign-on' })
            .click();
        await atProvider(page, email);

        await expect(page).toHaveURL(/\/settings\/profile$/);
        await expect(
            page.getByText('Nothing changed yet. Do the action again.'),
        ).toBeVisible();
        await open.click();
        await dialog.getByRole('button', { name: 'Delete my account' }).click();
        await expect(
            page.getByRole('link', { name: 'Log in with single sign-on' }),
        ).toBeVisible();
    });
});
