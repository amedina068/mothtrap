import { expect, test, type Page } from '@playwright/test';

import { fixtures, logInOnce, type E2eUser } from './fixtures';

/** The example.com emails in the HTML of the page, its data included. */
async function emailsInPage(page: Page): Promise<string[]> {
    const emails = (await page.content()).match(/[\w.+-]+@example\.com/g);

    return [...new Set(emails ?? [])].sort();
}

async function openMembers(page: Page, user: E2eUser): Promise<void> {
    await logInOnce(page, user);
    await page.goto('/members');
    await expect(
        page.getByRole('heading', { level: 1, name: 'Members' }),
    ).toBeVisible();
}

function memberRow(page: Page, name: string) {
    return page
        .getByRole('list', { name: 'Members' })
        .getByRole('listitem')
        .filter({ hasText: name });
}

test.describe('member emails (T-041)', () => {
    test('a member sees names and roles, and no email of another person', async ({
        page,
    }) => {
        const { users } = fixtures();
        await openMembers(page, users.member);

        await expect(
            memberRow(page, users.owner.name).getByText('Owner', {
                exact: true,
            }),
        ).toBeVisible();
        await expect(
            memberRow(page, users.member.name).getByText('Member', {
                exact: true,
            }),
        ).toBeVisible();

        // The page text and the page data hold only the email of the
        // signed-in user (the shared auth prop).
        await expect(
            page.getByRole('main').getByText(/@example\.com/),
        ).toHaveCount(0);
        expect(await emailsInPage(page)).toEqual([users.member.email]);
    });

    test('an owner sees the email of each member', async ({ page }) => {
        const { users } = fixtures();
        await openMembers(page, users.owner);

        await expect(
            memberRow(page, users.member.name).getByText(users.member.email),
        ).toBeVisible();
        await expect(
            memberRow(page, users.twoFactor.name).getByText(
                users.twoFactor.email,
            ),
        ).toBeVisible();
    });
});
