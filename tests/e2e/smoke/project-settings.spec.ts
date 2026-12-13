import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    createProject,
    deleteProject,
    fixtures,
    logInOnce,
} from '../fixtures';

async function openSettings(page: Page, id: number): Promise<void> {
    await page.goto(`/projects/${id}/settings`);
    await expect(
        page.getByRole('heading', { level: 1, name: 'Project settings' }),
    ).toBeVisible();
}

test.describe('project settings page', () => {
    test('renames the project, and the sidebar shows the new name', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects');
        const project = await createProject(page, 'Settings Example');

        try {
            await openSettings(page, project.id);
            const main = page.getByRole('main');
            await expect(
                main.getByRole('heading', { level: 2, name: 'General' }),
            ).toBeVisible();
            await expect(
                main.getByRole('heading', {
                    level: 2,
                    name: 'Personal data (PII)',
                }),
            ).toBeVisible();
            // QA-non-technical-6: grouping and PII have a short explanation.
            await expect(main.getByText(/same fingerprint/)).toBeVisible();
            await expect(main.getByText(/can identify a person/)).toBeVisible();
            await checkEveryViewport(page, 'project-settings');

            const save = main.getByRole('button', {
                name: 'Save the settings',
            });
            await expect(save).toBeDisabled();

            await main.getByLabel('Name').fill('Settings Example renamed');
            // The radio is visually hidden. A user clicks its label.
            await main.getByText('Python', { exact: true }).click();
            await expect(
                main.getByRole('radio', { name: 'Python' }),
            ).toBeChecked();
            await save.click();

            await expect(
                page.getByText('Project settings saved.'),
            ).toBeVisible();
            project.name = 'Settings Example renamed';
            await expect(
                page
                    .getByRole('navigation', { name: 'Main' })
                    .getByRole('button', {
                        name: 'Current project: Settings Example renamed',
                    }),
            ).toBeVisible();
            await expect(save).toBeDisabled();

            await page.reload();
            await expect(main.getByLabel('Name')).toHaveValue(
                'Settings Example renamed',
            );
            await expect(
                main.getByRole('radio', { name: 'Python' }),
            ).toBeChecked();
        } finally {
            await deleteProject(page, project);
        }
    });

    test('adds and removes PII key words', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects');
        const project = await createProject(page, 'Pii Example');

        try {
            await openSettings(page, project.id);
            const main = page.getByRole('main');

            const word = main.getByLabel('Extra key words');
            await word.fill('IBAN');
            await word.press('Enter');
            await word.fill('phone');
            await main.getByRole('button', { name: 'Add the word' }).click();
            await expect(
                main.getByRole('button', { name: 'Remove iban' }),
            ).toBeVisible();

            await main.getByRole('button', { name: 'Remove phone' }).click();
            await expect(
                main.getByRole('button', { name: 'Remove phone' }),
            ).toHaveCount(0);

            await main.getByLabel('Use the default rules').uncheck();
            await main
                .getByRole('button', { name: 'Save the settings' })
                .click();
            await expect(
                page.getByText('Project settings saved.'),
            ).toBeVisible();

            await page.reload();
            await expect(
                main.getByRole('button', { name: 'Remove iban' }),
            ).toBeVisible();
            await expect(
                main.getByRole('button', { name: 'Remove phone' }),
            ).toHaveCount(0);
            await expect(
                main.getByLabel('Use the default rules'),
            ).not.toBeChecked();
        } finally {
            await deleteProject(page, project);
        }
    });

    test('shows the server error under an empty name', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects');
        const project = await createProject(page, 'Error Example');

        try {
            await openSettings(page, project.id);
            const main = page.getByRole('main');
            const name = main.getByLabel('Name');
            await name.fill('');
            await main
                .getByRole('button', { name: 'Save the settings' })
                .click();

            await expect(name).toHaveAttribute('aria-invalid', 'true');
            await expect(name).toHaveAccessibleDescription(
                'The name field is required.',
            );
        } finally {
            await deleteProject(page, project);
        }
    });

    test('a member sees the settings read-only', async ({ page }) => {
        const { users, projects } = fixtures();
        await logInOnce(page, users.member);
        await openSettings(page, projects[0].id);

        const main = page.getByRole('main');
        await expect(
            main.getByText(
                'Only an admin or an owner can change these settings.',
            ),
        ).toBeVisible();
        await expect(main.getByLabel('Name')).toBeDisabled();
        await expect(main.getByLabel('Use the default rules')).toBeDisabled();
        await expect(
            main.getByRole('button', { name: 'Save the settings' }),
        ).toHaveCount(0);
        await expect(main.getByLabel('Extra key words')).toHaveCount(0);
        await checkEveryViewport(page, 'project-settings-read-only');
    });
});
