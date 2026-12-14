import { expect, test } from '@playwright/test';

import {
    createProject,
    deleteProject,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
    type E2eProject,
} from './fixtures';

/** The projects that a test made. afterEach deletes them (B-037). */
const created: E2eProject[] = [];

test.describe('delete a project', () => {
    test.afterEach(async ({ page }) => {
        // A project that the test deleted is not an error.
        for (const project of created.splice(0)) {
            await deleteProject(page, project);
        }
    });

    test('cancels, then deletes the project with its typed name', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        const project = await createProject(page, 'Delete Example', 'node');
        created.push(project);

        await page.goto(`/projects/${project.id}/settings`);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Project settings' }),
        ).toBeVisible();
        const main = page.getByRole('main');
        await expect(
            main.getByRole('heading', { level: 2, name: 'Delete the project' }),
        ).toBeVisible();

        const trigger = main.getByRole('button', {
            name: 'Delete the project',
        });
        await trigger.click();

        const dialog = page.getByRole('alertdialog', {
            name: 'Delete the project Delete Example?',
        });
        await expect(dialog).toBeVisible();
        await expect(dialog).toContainText(
            'All its issues and events go away.',
        );
        await expect(
            dialog.getByRole('button', { name: 'Cancel' }),
        ).toBeFocused();
        await expectNoAxeViolations(page);

        const confirm = dialog.getByRole('button', {
            name: 'Delete the project',
        });
        await expect(confirm).toBeDisabled();

        await dialog.getByRole('button', { name: 'Cancel' }).click();
        await expect(dialog).toHaveCount(0);
        await expect(trigger).toBeFocused();

        // The project is still there after Cancel.
        await page.reload();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Project settings' }),
        ).toBeVisible();

        await trigger.click();
        const name = dialog.getByLabel('Project name');
        await name.fill('Delete Exampl');
        await expect(confirm).toBeDisabled();
        await name.fill('Delete Example');
        await expect(confirm).toBeEnabled();
        await confirm.click();

        await expect(page).toHaveURL(/\/projects$/);
        await expect(
            page.getByText('Project Delete Example deleted.'),
        ).toBeVisible();
        const settings = await page.request.get(
            `/projects/${project.id}/settings`,
        );
        expect(settings.status()).toBe(404);
    });

    test('a member cannot delete a project', async ({ page }) => {
        const { users, projects } = fixtures();
        await logInOnce(page, users.member);
        await page.goto(`/projects/${projects[0].id}/settings`);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Project settings' }),
        ).toBeVisible();

        await expect(
            page.getByRole('button', { name: 'Delete the project' }),
        ).toHaveCount(0);
    });
});
