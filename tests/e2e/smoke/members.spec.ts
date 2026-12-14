import { expect, test, type Browser, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    fixtures,
    jsonHeaders,
    logInOnce,
} from '../fixtures';

type PageMember = { id: number; name: string; role: string };

const JOINER = { name: 'Rex Example', role: 'member' };

/** Waits for the page h1 before any other step (B-025). */
async function openMembers(page: Page): Promise<void> {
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

/** The Inertia page object of a GET request, as the signed-in user. */
async function pageData(page: Page, url: string) {
    const html = await (await page.request.get(url)).text();
    const data =
        /<script data-page="app" type="application\/json">(.*?)<\/script>/s.exec(
            html,
        );

    if (data === null) {
        throw new Error(`No page data on ${url}.`);
    }

    return JSON.parse(data[1]);
}

async function members(page: Page): Promise<PageMember[]> {
    return (await pageData(page, '/members')).props.members;
}

/**
 * Invites a new person as the signed-in owner, then accepts the link as a
 * guest in a separate browser context. Returns the new member.
 */
async function joinByInvitation(
    page: Page,
    browser: Browser,
    email: string,
): Promise<PageMember> {
    const invite = await page.request.post('/members/invitations', {
        headers: await jsonHeaders(page),
        data: { email, role: JOINER.role },
        maxRedirects: 0,
    });
    expect(invite.status(), 'invite').toBe(302);
    const url: string = (await pageData(page, '/members')).flash.invitation.url;

    const guest = await browser.newContext({ baseURL: page.url() });

    try {
        const guestPage = await guest.newPage();
        await guestPage.request.get(url);
        const accept = await guestPage.request.post(url, {
            headers: await jsonHeaders(guestPage),
            data: {
                name: JOINER.name,
                password: fixtures().password,
                password_confirmation: fixtures().password,
            },
            maxRedirects: 0,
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
    let joined: PageMember | null = null;
    let changedRole: { id: number; role: string } | null = null;

    test.afterEach(async ({ page }) => {
        if (changedRole !== null) {
            await page.request.patch(`/members/${changedRole.id}`, {
                headers: await jsonHeaders(page),
                data: { role: changedRole.role },
                maxRedirects: 0,
            });
            changedRole = null;
        }

        if (joined !== null) {
            const id = joined.id;

            if ((await members(page)).some((row) => row.id === id)) {
                await page.request.delete(`/members/${id}`, {
                    headers: await jsonHeaders(page),
                    maxRedirects: 0,
                });
            }

            joined = null;
        }
    });

    test('an owner sees the controls, and the last owner has none', async ({
        page,
    }) => {
        test.slow();
        const { users } = fixtures();
        await logInOnce(page, users.owner);
        await openMembers(page);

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
        await logInOnce(page, users.member);
        await openMembers(page);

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
        const name = users.twoFactor.name;
        await logInOnce(page, users.owner);
        await openMembers(page);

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
        await logInOnce(page, fixtures().users.owner);
        await openMembers(page);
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
