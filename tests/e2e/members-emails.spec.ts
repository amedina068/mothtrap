import { expect, test, type Page } from '@playwright/test';

import { fixtures, memberRow, openMembers } from './fixtures';

/** The example.com emails in the HTML of the page, its data included. */
async function emailsInPage(page: Page): Promise<string[]> {
    const emails = (await page.content()).match(/[\w.+-]+@example\.com/g);

    return [...new Set(emails ?? [])].sort();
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
            memberRow(page, users.twoFactor[0].name).getByText(
                users.twoFactor[0].email,
            ),
        ).toBeVisible();
    });
});
