import { expect, test } from '@playwright/test';

import {
    checkEveryViewport,
    deleteProject,
    fixtures,
    logInOnce,
    type E2eProject,
} from '../fixtures';

/** The projects that a test made. afterEach deletes them (B-037). */
const created: E2eProject[] = [];

test.describe('new project page', () => {
    test.afterEach(async ({ page }) => {
        // A held request must not block the cleanup.
        await page.unrouteAll({ behavior: 'ignoreErrors' });

        for (const project of created.splice(0)) {
            await deleteProject(page, project);
        }
    });

    test('creates a project and opens its setup guide', async ({ page }) => {
        test.slow();
        // The create redirects to the setup guide. Keep the id at once, so
        // afterEach deletes the project also after a timeout.
        page.on('request', (request) => {
            const id = /\/projects\/(\d+)\/first-event$/.exec(request.url());

            if (
                id &&
                !created.some((project) => project.id === Number(id[1]))
            ) {
                created.push({ id: Number(id[1]), name: 'Checkout API' });
            }
        });

        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects/create');

        await expect(
            page.getByRole('heading', { level: 1, name: 'New project' }),
        ).toBeVisible();
        await checkEveryViewport(page, 'projects-create');

        const name = page.getByLabel('Name');
        await expect(name).toHaveAttribute('placeholder', 'Checkout API');
        await name.fill('Checkout API');
        // The radio is visually hidden. A user clicks its label.
        await page.getByText('Node.js', { exact: true }).click();
        await expect(
            page.getByRole('radio', { name: 'Node.js' }),
        ).toBeChecked();

        // Hold the request: the button is busy and sends one request.
        let release: () => void = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));
        let posts = 0;
        await page.route('**/projects', async (route) => {
            if (route.request().method() === 'POST') {
                posts++;
                await held;
            }

            await route.continue();
        });

        // B-039: a keyboard user submits. The busy button keeps the focus,
        // and a second Enter sends no second request.
        const submit = page.getByRole('button', { name: 'Create the project' });
        await submit.focus();
        await page.keyboard.press('Enter');
        await expect(submit).toHaveAttribute('aria-busy', 'true');
        await expect(submit).toHaveAttribute('aria-disabled', 'true');
        await expect(submit).not.toHaveAttribute('disabled');
        await expect(submit).toBeFocused();
        await page.keyboard.press('Enter');
        await expect(submit).toBeFocused();
        release();

        await expect(page).toHaveURL(/\/projects\/\d+\/first-event$/);
        expect(posts).toBe(1);
        expect(created).toHaveLength(1);
        await expect(
            page.getByRole('navigation', { name: 'Main' }).getByRole('button', {
                name: 'Current project: Checkout API',
            }),
        ).toBeVisible();

        // The setup guide has the steps of the platform, with the new
        // server key in them.
        await expect(
            page.getByRole('tab', { name: 'Node.js' }),
        ).toHaveAttribute('aria-selected', 'true');
        await expect(
            page.getByRole('group', { name: 'Code of step 2' }),
        ).toContainText(/mts_[0-9a-f]{32}/);
        await expect(page.getByText('mts_...')).toHaveCount(0);
    });

    test('shows the server error under an empty name', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects/create');
        await expect(
            page.getByRole('heading', { level: 1, name: 'New project' }),
        ).toBeVisible();

        // QA-ux-2: no browser bubble. The form shows the server text.
        await page.getByRole('button', { name: 'Create the project' }).click();

        const name = page.getByLabel('Name');
        await expect(name).toHaveAttribute('aria-invalid', 'true');
        await expect(name).toHaveAccessibleDescription(
            'The name field is required.',
        );
        await expect(page).toHaveURL(/\/projects\/create$/);
        await checkEveryViewport(page, 'projects-create-error');
    });
});
