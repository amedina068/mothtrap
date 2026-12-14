import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    fixtures,
    openMembers,
    pageData,
    sendJson,
} from './fixtures';

type E2eInvitation = { id: number; email: string };

async function invitations(page: Page): Promise<E2eInvitation[]> {
    return (await pageData(page, '/members')).props
        .invitations as E2eInvitation[];
}

function invitationRow(page: Page, email: string) {
    return page
        .getByRole('list', { name: 'Open invitations' })
        .getByRole('listitem')
        .filter({ hasText: email });
}

/** The computed color of the `text-destructive` token on this page. */
async function destructiveColor(page: Page): Promise<string> {
    return page.evaluate(() => {
        const probe = document.createElement('span');
        probe.className = 'text-destructive';
        document.body.append(probe);
        const value = getComputedStyle(probe).color;
        probe.remove();

        return value;
    });
}

test.describe('invitations', () => {
    // The emails that a test invited. afterEach revokes their invitations,
    // also after a timeout of the test (B-037).
    let invited: string[] = [];

    test.afterEach(async ({ page }) => {
        if (invited.length === 0) {
            return;
        }

        await openMembers(page, fixtures().users.owner);

        for (const invitation of await invitations(page)) {
            if (invited.includes(invitation.email)) {
                await sendJson(
                    page,
                    'DELETE',
                    `/members/invitations/${invitation.id}`,
                    {},
                );
            }
        }

        invited = [];
    });

    test('an owner makes a link, copies it, and revokes the invitation', async ({
        page,
        context,
    }) => {
        test.slow();
        await context.grantPermissions(['clipboard-read', 'clipboard-write']);
        const email = `ivy-${Date.now()}@example.com`;
        invited.push(email);
        await openMembers(page, fixtures().users.owner);

        const form = page.getByRole('form', { name: 'Invite a person' });
        await form.getByLabel('Email address').fill(email);
        await form.getByLabel('Role').selectOption('admin');
        await form.getByRole('button', { name: 'Make a link' }).click();

        const link = page.getByRole('status').filter({
            hasText: `Send this link to ${email}`,
        });
        await expect(link).toBeVisible();
        await expect(form.getByLabel('Email address')).toHaveValue('');

        const copy = link.getByRole('button', {
            name: 'Copy the invitation link',
        });
        await copy.click();
        const copied = await page.evaluate(() =>
            navigator.clipboard.readText(),
        );
        expect(copied).toMatch(/\/invitations\/[\w-]{20,}$/);
        await expect(link.getByText(copied)).toBeVisible();

        const row = invitationRow(page, email);
        await expect(row).toContainText('Admin');
        await expect(row).toContainText(/Expires in \d+d/);

        // QA-ux-5: the revoke button has the destructive color, like Remove
        // on a member.
        const revoke = row.getByRole('button', {
            name: `Revoke the invitation for ${email}`,
        });
        expect(
            await revoke.evaluate((element) => getComputedStyle(element).color),
        ).toBe(await destructiveColor(page));

        await checkEveryViewport(page, 'members-invitations');
        await page.setViewportSize({ width: 1280, height: 800 });

        await revoke.click();
        const dialog = page.getByRole('alertdialog', {
            name: `Revoke the invitation for ${email}?`,
        });
        await expect(dialog).toContainText('The link stops working.');
        await expect(
            dialog.getByRole('button', { name: 'Cancel' }),
        ).toBeFocused();
        await dialog
            .getByRole('button', { name: 'Revoke the invitation' })
            .click();

        await expect(dialog).toHaveCount(0);
        await expect(row).toHaveCount(0);
        await expect(
            page.getByText('Invitation revoked. The link does not work now.'),
        ).toBeVisible();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Members' }),
        ).toBeFocused();
        expect(
            (await invitations(page)).some((item) => item.email === email),
        ).toBe(false);
    });

    test('a new link clears the old link before the result shows', async ({
        page,
    }) => {
        const first = `una-${Date.now()}@example.com`;
        const second = `vic-${Date.now()}@example.com`;
        invited.push(first, second);
        await openMembers(page, fixtures().users.owner);

        const form = page.getByRole('form', { name: 'Invite a person' });
        await form.getByLabel('Email address').fill(first);
        await form.getByRole('button', { name: 'Make a link' }).click();
        await expect(
            page.getByText(`Send this link to ${first}`),
        ).toBeVisible();

        // Hold the second request, so the test sees the state in flight.
        let release = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));
        await page.route('**/members/invitations', async (route) => {
            await held;
            await route.continue();
        });

        await form.getByLabel('Email address').fill(second);
        await form.getByRole('button', { name: 'Make a link' }).click();
        await expect(page.getByText(/Send this link to/)).toHaveCount(0);
        await expect(
            form.getByRole('button', { name: 'Make a link' }),
        ).toBeDisabled();

        release();
        await expect(
            page.getByText(`Send this link to ${second}`),
        ).toBeVisible();
        await expect(page.getByText(`Send this link to ${first}`)).toHaveCount(
            0,
        );
    });

    test('a wrong email shows an inline error on the field', async ({
        page,
    }) => {
        await openMembers(page, fixtures().users.owner);

        const form = page.getByRole('form', { name: 'Invite a person' });
        const email = form.getByLabel('Email address');
        await email.fill('not-an-email');
        await form.getByRole('button', { name: 'Make a link' }).click();

        await expect(email).toHaveAttribute('aria-invalid', 'true');
        await expect(email).toHaveAccessibleDescription(/valid email/);
        await expect(page.getByText(/Send this link to/)).toHaveCount(0);
    });

    test('a member sees no invite form, no invitations and no link', async ({
        page,
    }) => {
        await openMembers(page, fixtures().users.member);

        await expect(
            page.getByRole('form', { name: 'Invite a person' }),
        ).toHaveCount(0);
        await expect(
            page.getByRole('heading', { name: 'Open invitations' }),
        ).toHaveCount(0);

        const data = await pageData(page, '/members');
        expect(data.props.invitations).toEqual([]);
        expect(JSON.stringify(data)).not.toMatch(/\/invitations\//);
    });
});
