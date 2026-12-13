import { expect, test } from '@playwright/test';

import {
    checkEveryViewport,
    deleteProject,
    fixtures,
    logInOnce,
    type E2eProject,
} from '../fixtures';

test.describe('new project page', () => {
    test('creates a project and opens its setup guide', async ({ page }) => {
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

        const submit = page.getByRole('button', { name: 'Create the project' });
        let project: E2eProject | undefined;

        try {
            await submit.click();
            await expect(submit).toBeDisabled();
            await expect(submit).toHaveAttribute('aria-busy', 'true');
            release();

            await expect(page).toHaveURL(/\/projects\/\d+\/first-event$/);
            project = {
                id: Number(/\/projects\/(\d+)\//.exec(page.url())?.[1]),
                name: 'Checkout API',
            };
            expect(posts).toBe(1);
            await expect(
                page
                    .getByRole('navigation', { name: 'Main' })
                    .getByRole('button', {
                        name: 'Current project: Checkout API',
                    }),
            ).toBeVisible();
        } finally {
            release();
            await page.unrouteAll({ behavior: 'wait' });

            if (project) {
                await deleteProject(page, project);
            }
        }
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
