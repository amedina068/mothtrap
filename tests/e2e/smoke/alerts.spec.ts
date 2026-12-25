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
 * project gets the rules "New issues" and "Regressions". Returns the project id.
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
    const response = await page.request.delete(`/projects/${id}`, {
        form: { confirm_name: name },
        headers: await csrfHeaders(page),
        maxRedirects: 0,
    });
    expect(response.status(), `delete the project ${name}`).toBe(302);
}

test.describe('alert rules page', () => {
    test('shows the rules and the channels from the server', async ({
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

        // A rule card has an h2. The channel names are list items too.
        const rules = page
            .getByRole('main')
            .getByRole('listitem')
            .filter({ has: page.getByRole('heading', { level: 2 }) });
        await expect(rules).toHaveCount(3);

        const spikes = rules.filter({
            has: page.getByRole('heading', { level: 2, name: 'Spikes' }),
        });
        await expect(spikes.getByText('Send when')).toBeVisible();
        await expect(spikes).toContainText('500 events in 60 minutes');
        // The rule stores channel ids. The page names them.
        await expect(spikes).toContainText('Incident bot');
        await expect(
            spikes.getByRole('button', { name: 'Delete the rule Spikes' }),
        ).toBeVisible();

        await checkEveryViewport(page, 'alerts-index');

        // The rule editor opens with the values of the rule.
        await spikes
            .getByRole('button', { name: 'Edit the rule Spikes' })
            .click();
        const editor = page.getByRole('dialog', { name: 'Edit Spikes' });
        await expect(editor.getByLabel('Events')).toHaveValue('500');
        await page.keyboard.press('Escape');
        await expect(editor).toHaveCount(0);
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
            page.getByRole('main').getByRole('heading', { level: 2 }).first(),
        ).toBeVisible();
        await expect(
            page.getByRole('button', { name: /^Delete the rule/ }),
        ).toHaveCount(0);
        await expect(page.getByRole('button', { name: /^Pause/ })).toHaveCount(
            0,
        );
    });

    test.describe('on a new project', () => {
        // Kept at this level, so afterEach deletes the project also after a
        // timeout. A `finally` in the test body does not run after a timeout.
        let created: { id: number; name: string } | null = null;

        test.beforeEach(async ({ page }) => {
            const name = `Alerts e2e ${Date.now()}`;
            await logInOnce(page, fixtures().users.owner);
            created = { id: await createProject(page, name), name };
            await page.goto(`/projects/${created.id}/alerts`);
            await expect(
                page.getByRole('heading', { level: 1, name: 'Alert rules' }),
            ).toBeVisible();
        });

        test.afterEach(async ({ page }) => {
            if (created !== null) {
                await deleteProject(page, created.id, created.name);
                created = null;
            }
        });

        // The demo rule "Regressions" of the other project has these channels.
        test('shows the default rules with the channels of the other project', async ({
            page,
        }) => {
            for (const name of ['New issues', 'Regressions']) {
                const rule = page
                    .getByRole('main')
                    .getByRole('listitem')
                    .filter({
                        has: page.getByRole('heading', { level: 2, name }),
                    });
                await expect(rule.getByText('#errors on Slack')).toBeVisible();
                await expect(rule.getByText('Incident bot')).toBeVisible();
                await expect(rule.getByText('On-call email')).toHaveCount(0);
            }

            await expectNoAxeViolations(page);
        });

        test('pauses, resumes and deletes the rule, and a failed delete can be tried again', async ({
            page,
        }) => {
            test.slow();
            const id = created?.id;
            const rule = page
                .getByRole('main')
                .getByRole('listitem')
                .filter({
                    has: page.getByRole('heading', {
                        level: 2,
                        name: 'New issues',
                    }),
                });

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
            await expect(rule).toHaveCount(0);
            // The delete button left with its row. Focus goes to the h1.
            await expect(
                page.getByRole('heading', { level: 1, name: 'Alert rules' }),
            ).toBeFocused();

            await checkEveryViewport(page, 'alerts-index-empty');
        });
    });
});
