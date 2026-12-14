import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    fixtures,
    members,
    openMembers,
    pageData,
    pageProps,
    sendJson,
} from '../fixtures';

/** Makes an invitation as the signed-in owner and returns its link. */
async function invite(page: Page, email: string): Promise<string> {
    const response = await sendJson(page, 'POST', '/members/invitations', {
        email,
        role: 'member',
    });
    expect(response.status(), 'invite').toBe(302);
    const { invitation } = (await pageData(page, '/members')).flash as {
        invitation: { url: string };
    };

    return invitation.url;
}

test.describe('accept an invitation', () => {
    // The changes that a test makes. afterEach undoes them as the owner,
    // also after a timeout of the test (B-037).
    let joinedName: string | null = null;
    let invitedEmail: string | null = null;

    test.afterEach(async ({ page }) => {
        await openMembers(page, fixtures().users.owner);

        if (joinedName !== null) {
            const member = (await members(page)).find(
                (row) => row.name === joinedName,
            );

            if (member !== undefined) {
                await sendJson(page, 'DELETE', `/members/${member.id}`, {});
            }

            joinedName = null;
        }

        if (invitedEmail !== null) {
            const open = (await pageData(page, '/members')).props
                .invitations as { id: number; email: string }[];

            for (const row of open.filter((r) => r.email === invitedEmail)) {
                await sendJson(
                    page,
                    'DELETE',
                    `/members/invitations/${row.id}`,
                    {},
                );
            }

            invitedEmail = null;
        }
    });

    test('a guest makes an account and joins, then the link stops working', async ({
        page,
        browser,
    }) => {
        test.slow();
        const stamp = Date.now();
        const email = `joe-${stamp}@example.com`;
        const name = `Joe Example ${stamp}`;
        invitedEmail = email;
        await openMembers(page, fixtures().users.owner);
        const url = await invite(page, email);
        const token = url.split('/').pop()!;

        const guest = await browser.newContext();
        const guestPage = await guest.newPage();

        try {
            await guestPage.goto(url);
            await expect(
                guestPage.getByRole('heading', {
                    level: 1,
                    name: 'Join an organization',
                }),
            ).toBeVisible();
            await expect(guestPage.getByRole('main')).toContainText(
                `as member with ${email}.`,
            );

            // UX-7: the token is in the URL only, not in the text or props.
            expect(
                await guestPage.evaluate(() => document.body.innerText),
            ).not.toContain(token);
            expect(JSON.stringify(await pageProps(guestPage))).not.toContain(
                token,
            );
            await checkEveryViewport(guestPage, 'accept-invitation');

            await guestPage.getByLabel('Your name').fill(name);
            await guestPage
                .getByLabel('Password', { exact: true })
                .fill(fixtures().password);
            await guestPage
                .getByLabel('Password again')
                .fill(`${fixtures().password}-other`);
            await guestPage
                .getByRole('button', { name: 'Make the account and join' })
                .click();

            const password = guestPage.getByLabel('Password', { exact: true });
            await expect(password).toHaveAttribute('aria-invalid', 'true');
            await expect(password).toBeFocused();
            await expect(password).toHaveValue('');

            await password.fill(fixtures().password);
            await guestPage
                .getByLabel('Password again')
                .fill(fixtures().password);
            joinedName = name;
            await guestPage
                .getByRole('button', { name: 'Make the account and join' })
                .click();

            await expect(guestPage).toHaveURL(/\/projects$/);
            await expect(guestPage.getByText(/^You joined /)).toBeVisible();

            await guestPage.goto(url);
            await expect(
                guestPage.getByText('This invitation link does not work.'),
            ).toBeVisible();
        } finally {
            await guest.close();
        }
    });

    test('another signed-in user must log out first', async ({ page }) => {
        const email = `kim-${Date.now()}@example.com`;
        invitedEmail = email;
        await openMembers(page, fixtures().users.owner);
        const url = await invite(page, email);

        await page.goto(url);
        await expect(
            page.getByText('You are logged in with another email address.', {
                exact: false,
            }),
        ).toBeVisible();
        await expect(
            page.getByRole('button', { name: 'Log out' }),
        ).toBeVisible();
        await expect(page.getByRole('button', { name: /join/i })).toHaveCount(
            0,
        );
    });
});
