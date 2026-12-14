import { expect, test, type Browser, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    fixtures,
    memberRow,
    members,
    openMembers,
    pageData,
    sendJson,
    type E2eMember,
} from '../fixtures';

const JOINER = { name: 'Rex Example', role: 'member' };

/**
 * Invites a new person as the signed-in owner, then accepts the link as a
 * guest in a separate browser context. Returns the new member.
 */
async function joinByInvitation(
    page: Page,
    browser: Browser,
    email: string,
): Promise<E2eMember> {
    const invite = await sendJson(page, 'POST', '/members/invitations', {
        email,
        role: JOINER.role,
    });
    expect(invite.status(), 'invite').toBe(302);
    const { invitation } = (await pageData(page, '/members')).flash as {
        invitation: { url: string };
    };
    const url = invitation.url;

    const guest = await browser.newContext({ baseURL: page.url() });

    try {
        const guestPage = await guest.newPage();
        await guestPage.request.get(url);
        const accept = await sendJson(guestPage, 'POST', url, {
            name: JOINER.name,
            password: fixtures().password,
            password_confirmation: fixtures().password,
        });
        expect(accept.status(), 'accept').toBe(302);
    } finally {
        await guest.close();
    }

    const member = (await members(page)).find(
        (row) => row.name === JOINER.name,
    );

    if (member === undefined) {
        throw new Error('The new member is not on the members page.');
    }

    return member;
}

test.describe('members page', () => {
    // The changes that a test makes. afterEach undoes them, also after a
    // timeout of the test (B-037).
    let joined: E2eMember | null = null;
    let changedRole: { id: number; role: string } | null = null;

    test.afterEach(async ({ page }) => {
        if (changedRole !== null) {
            await sendJson(page, 'PATCH', `/members/${changedRole.id}`, {
                role: changedRole.role,
            });
            changedRole = null;
        }

        if (joined !== null) {
            const id = joined.id;

            if ((await members(page)).some((row) => row.id === id)) {
                await sendJson(page, 'DELETE', `/members/${id}`, {});
            }

            joined = null;
        }
    });

    test('an owner sees the controls, and the last owner has none', async ({
        page,
    }) => {
        test.slow();
        const { users } = fixtures();
        await openMembers(page, users.owner);

        const owner = memberRow(page, users.owner.name);
        await expect(owner.getByText('(you)')).toBeVisible();
        await expect(
            owner.getByText('The organization must keep at least one owner.'),
        ).toBeVisible();
        await expect(owner.getByRole('combobox')).toHaveCount(0);
        await expect(owner.getByRole('button')).toHaveCount(0);

        const member = memberRow(page, users.member.name);
        await expect(
            member.getByRole('combobox', {
                name: `Role of ${users.member.name}`,
            }),
        ).toHaveValue('member');

        // QA-ux-5: Remove has the destructive color.
        const remove = member.getByRole('button', {
            name: `Remove ${users.member.name}`,
        });
        const color = await remove.evaluate(
            (element) => getComputedStyle(element).color,
        );
        const destructive = await page.evaluate(() => {
            const probe = document.createElement('span');
            probe.className = 'text-destructive';
            document.body.append(probe);
            const value = getComputedStyle(probe).color;
            probe.remove();

            return value;
        });
        expect(color).toBe(destructive);

        await checkEveryViewport(page, 'members-index');
    });

    test('a member sees a read-only list', async ({ page }) => {
        const { users } = fixtures();
        await openMembers(page, users.member);

        await expect(
            page.getByText('Only an owner or an admin can change the members.'),
        ).toBeVisible();
        await expect(page.getByRole('main').getByRole('combobox')).toHaveCount(
            0,
        );
        await expect(
            page.getByRole('main').getByRole('button', { name: /^Remove/ }),
        ).toHaveCount(0);
        await checkEveryViewport(page, 'members-read-only');
    });

    test('changes the role of a member', async ({ page }) => {
        const { users } = fixtures();
        const name = users.twoFactor[0].name;
        await openMembers(page, users.owner);

        const id = (await members(page)).find((row) => row.name === name)!.id;
        changedRole = { id, role: 'member' };

        const role = memberRow(page, name).getByRole('combobox', {
            name: `Role of ${name}`,
        });
        await role.focus();
        await expect(role).toBeFocused();
        await role.selectOption('admin');

        await expect(page.getByText(`${name} is now admin.`)).toBeVisible();
        await expect(role).toHaveValue('admin');
        await expect(role).toBeFocused();
        await page.reload();
        await expect(
            memberRow(page, name).getByRole('combobox', {
                name: `Role of ${name}`,
            }),
        ).toHaveValue('admin');
    });

    test('removes a member after a confirm, and the focus goes to the h1', async ({
        page,
        browser,
    }) => {
        test.slow();
        await openMembers(page, fixtures().users.owner);
        joined = await joinByInvitation(
            page,
            browser,
            `rex-${Date.now()}@example.com`,
        );
        await openMembers(page);

        await memberRow(page, JOINER.name)
            .getByRole('button', { name: `Remove ${JOINER.name}` })
            .click();
        const dialog = page.getByRole('alertdialog', {
            name: `Remove ${JOINER.name} from the organization?`,
        });
        await expect(dialog).toContainText('Their assigned issues get no');
        await expect(
            dialog.getByRole('button', { name: 'Cancel' }),
        ).toBeFocused();
        await dialog.getByRole('button', { name: 'Remove the member' }).click();

        await expect(dialog).toHaveCount(0);
        await expect(memberRow(page, JOINER.name)).toHaveCount(0);
        await expect(
            page.getByText(`${JOINER.name} was removed.`),
        ).toBeVisible();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Members' }),
        ).toBeFocused();
    });
});
