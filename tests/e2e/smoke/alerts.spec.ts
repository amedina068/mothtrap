import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from '../fixtures';

/** The headers of a form request that Laravel accepts as same-site. */
async function csrfHeaders(page: Page): Promise<Record<string, string>> {
    const cookie = (await page.context().cookies()).find(
        (item) => item.name === 'XSRF-TOKEN',
    );

    return { 'X-XSRF-TOKEN': decodeURIComponent(cookie?.value ?? '') };
}

/**
 * Creates a project through the server, as the projects form does. A new
 * project gets the default "New issues" rule. Returns the project id.
 */
async function createProject(page: Page, name: string): Promise<number> {
    await page.goto('/projects');
    const response = await page.request.post('/projects', {
        form: { name, platform: 'php' },
        headers: await csrfHeaders(page),
        maxRedirects: 0,
    });
    expect(response.status()).toBe(302);

    const id = /\/projects\/(\d+)\//.exec(response.headers().location ?? '');
    expect(id, 'the redirect names the new project').not.toBeNull();

    return Number(id?.[1]);
}

async function deleteProject(
    page: Page,
    id: number,
    name: string,
): Promise<void> {
    await page.request.delete(`/projects/${id}`, {
        form: { confirm_name: name },
        headers: await csrfHeaders(page),
        maxRedirects: 0,
    });
}

test.describe('alert rules page', () => {
    test('lists each rule with its trigger, scope and channels', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        const storefront = projects.find(
            (project) => project.name === 'Storefront',
        );
        await logInOnce(page, users.owner);
        await page.goto(`/projects/${storefront?.id}/alerts`);

        await expect(
            page.getByRole('heading', { level: 1, name: 'Alert rules' }),
        ).toBeVisible();

        const main = page.getByRole('main');
        // A rule card has an h2. The channel names are list items too.
        const rules = main
            .getByRole('listitem')
            .filter({ has: page.getByRole('heading', { level: 2 }) });
        await expect(rules).toHaveCount(3);

        const spikes = rules.filter({
            has: page.getByRole('heading', { level: 2, name: 'Spikes' }),
        });
        await expect(spikes).toContainText('500 events in 60 minutes');
        await expect(spikes).toContainText('All environments');
        await expect(spikes).toContainText('error or more severe');
        await expect(spikes).toContainText('Incident bot');
        await expect(spikes.getByText('Active')).toBeVisible();

        const production = rules.filter({
            has: page.getByRole('heading', {
                level: 2,
                name: 'New issues in production',
            }),
        });
        await expect(production).toContainText('A new issue');
        await expect(production).toContainText('production');
        await expect(production).toContainText('On-call email');
        await expect(
            production.getByRole('button', {
                name: 'Delete the rule New issues in production',
            }),
        ).toBeVisible();

        await checkEveryViewport(page, 'alerts-index');
    });

    test('a member reads the rules but has no actions', async ({ page }) => {
        const { users, projects } = fixtures();
        await logInOnce(page, users.member);
        await page.goto(`/projects/${projects[0].id}/alerts`);

        await expect(
            page.getByRole('heading', { level: 1, name: 'Alert rules' }),
        ).toBeVisible();
        await expect(
            page.getByText('Only an owner or an admin can change the rules.'),
        ).toBeVisible();
        await expect(
            page.getByRole('main').getByRole('listitem').first(),
        ).toBeVisible();
        await expect(
            page.getByRole('button', { name: /^Delete the rule/ }),
        ).toHaveCount(0);
        await expect(page.getByRole('button', { name: /^Pause/ })).toHaveCount(
            0,
        );
    });

    test('a new project shows the New issues rule, and the rule can be paused and deleted', async ({
        page,
    }) => {
        const { users } = fixtures();
        const name = `Alerts e2e ${Date.now()}`;
        await logInOnce(page, users.owner);
        const id = await createProject(page, name);

        try {
            await page.goto(`/projects/${id}/alerts`);
            await expect(
                page.getByRole('heading', { level: 1, name: 'Alert rules' }),
            ).toBeVisible();

            const rule = page
                .getByRole('main')
                .getByRole('listitem')
                .filter({
                    has: page.getByRole('heading', {
                        level: 2,
                        name: 'New issues',
                    }),
                });
            await expect(rule).toContainText('A new issue');
            await expect(rule).toContainText('All environments');
            await expect(
                rule.getByText('No channel. This rule sends nothing.'),
            ).toBeVisible();
            await expect(rule).toContainText('Never');
            await expectNoAxeViolations(page);

            await rule
                .getByRole('button', { name: 'Pause the rule New issues' })
                .click();
            await expect(rule.getByText('Paused')).toBeVisible();
            await rule
                .getByRole('button', { name: 'Resume the rule New issues' })
                .click();
            await expect(rule.getByText('Active')).toBeVisible();

            // A failed delete keeps the dialog open, so the user can try again.
            await page.route(`**/projects/${id}/alerts/*`, async (route) => {
                if (route.request().method() === 'DELETE') {
                    await route.fulfill({ status: 500, body: 'error' });
                } else {
                    await route.continue();
                }
            });

            await rule
                .getByRole('button', { name: 'Delete the rule New issues' })
                .click();
            const dialog = page.getByRole('alertdialog');
            await expect(dialog).toContainText('Delete the rule New issues?');
            await expect(
                dialog.getByRole('button', { name: 'Cancel' }),
            ).toBeFocused();
            await dialog
                .getByRole('button', { name: 'Delete the rule' })
                .click();
            await expect(
                page.getByText('The server had an error. Try again later.'),
            ).toBeVisible();
            await expect(dialog).toBeVisible();

            await page.unrouteAll({ behavior: 'wait' });
            await dialog
                .getByRole('button', { name: 'Delete the rule' })
                .click();
            await expect(dialog).toHaveCount(0);
            await expect(page.getByText('No alert rules.')).toBeVisible();

            await checkEveryViewport(page, 'alerts-index-empty');
        } finally {
            await page.unrouteAll({ behavior: 'ignoreErrors' });
            await deleteProject(page, id, name);
        }
    });
});
