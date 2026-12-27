import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    createProject,
    deleteProject,
    fixtures,
    logInOnce,
    type E2eProject,
} from '../fixtures';

/** The projects that a test made. afterEach deletes them (B-037). */
const created: E2eProject[] = [];

/** An environment that a test hid. afterEach shows it again (B-037). */
let hidden: { projectId: number; name: string } | null = null;

/** Logs in as the owner and makes a project for one test. */
async function ownerProject(page: Page, name: string): Promise<E2eProject> {
    await logInOnce(page, fixtures().users.owner);
    const project = await createProject(page, name, 'node');
    created.push(project);

    return project;
}

async function openSettings(page: Page, id: number): Promise<void> {
    await page.goto(`/projects/${id}/settings`);
    await expect(
        page.getByRole('heading', { level: 1, name: 'Project settings' }),
    ).toBeVisible();
}

/** The button that saves the closed part. */
const SAVE_ADVANCED = 'Save the advanced settings';

/** Opens the closed part of the project with the keyboard. */
async function openAdvanced(page: Page): Promise<void> {
    const summary = page.locator('main summary').filter({
        has: page.getByRole('heading', { level: 2, name: 'Advanced' }),
    });
    await summary.focus();
    await summary.press('Enter');
    await expect(
        page.getByRole('main').getByLabel('Event retention (days)'),
    ).toBeVisible();
}

test.describe('project settings page', () => {
    test.afterEach(async ({ page }) => {
        // deleteProject reads the current name, so a rename is no problem.
        for (const project of created.splice(0)) {
            await deleteProject(page, project);
        }

        if (hidden) {
            const { projectId, name } = hidden;
            hidden = null;
            await openSettings(page, projectId);
            const toggle = page.getByRole('switch', { name });

            if (!(await toggle.isChecked())) {
                await toggle.click();
                await expect(toggle).toBeChecked();
            }
        }
    });

    test('renames the project, and the sidebar shows the new name', async ({
        page,
    }) => {
        test.slow();
        const project = await ownerProject(page, 'Settings Example');

        await openSettings(page, project.id);
        const main = page.getByRole('main');
        await expect(
            main.getByRole('heading', { level: 2, name: 'Environments' }),
        ).toBeVisible();
        await expect(main.getByText('No environments yet')).toBeVisible();
        // The part is closed, and it shows the present values.
        await expect(main.getByText(/^Events stay 90 days\./)).toBeVisible();
        await expect(main.getByLabel('Event retention (days)')).toBeHidden();
        await checkEveryViewport(page, 'project-settings');

        const saveName = main.getByRole('button', { name: 'Save the name' });
        await expect(saveName).toBeDisabled();
        await main.getByLabel('Name').fill('Settings Example renamed');
        await saveName.click();
        await expect(saveName).toBeDisabled();

        await openAdvanced(page);
        // QA-non-technical-6: personal data has a short explanation.
        await expect(main.getByText(/can identify a person/)).toBeVisible();
        await checkEveryViewport(page, 'project-settings-advanced');
        const save = main.getByRole('button', { name: SAVE_ADVANCED });
        await expect(save).toBeDisabled();
        // The radio is visually hidden. A user clicks its label.
        await main.getByText('Python', { exact: true }).click();
        await expect(main.getByRole('radio', { name: 'Python' })).toBeChecked();
        await save.click();

        await expect(
            page.getByText('Project settings saved.').first(),
        ).toBeVisible();
        await expect(
            page.getByRole('navigation', { name: 'Main' }).getByRole('button', {
                name: 'Current project: Settings Example renamed',
            }),
        ).toBeVisible();
        await expect(save).toBeDisabled();

        await page.reload();
        await expect(main.getByLabel('Name')).toHaveValue(
            'Settings Example renamed',
        );
        await openAdvanced(page);
        await expect(main.getByRole('radio', { name: 'Python' })).toBeChecked();
    });

    test('adds and removes PII key words', async ({ page }) => {
        const project = await ownerProject(page, 'Pii Example');

        await openSettings(page, project.id);
        const main = page.getByRole('main');
        await openAdvanced(page);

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
        await main.getByRole('button', { name: SAVE_ADVANCED }).click();
        await expect(page.getByText('Project settings saved.')).toBeVisible();

        await page.reload();
        await openAdvanced(page);
        await expect(
            main.getByRole('button', { name: 'Remove iban' }),
        ).toBeVisible();
        await expect(
            main.getByRole('button', { name: 'Remove phone' }),
        ).toHaveCount(0);
        await expect(
            main.getByLabel('Use the default rules'),
        ).not.toBeChecked();
    });

    test('shows the server error under an empty name', async ({ page }) => {
        const project = await ownerProject(page, 'Error Example');

        await openSettings(page, project.id);
        const main = page.getByRole('main');
        const name = main.getByLabel('Name');
        await name.fill('');
        await main.getByRole('button', { name: 'Save the name' }).click();

        await expect(name).toHaveAttribute('aria-invalid', 'true');
        await expect(name).toHaveAccessibleDescription(
            'The name field is required.',
        );
    });

    test('hides an environment from the filters and shows it again', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        await logInOnce(page, users.owner);
        await openSettings(page, projects[0].id);

        const toggle = page
            .getByRole('main')
            .getByRole('switch', { name: 'staging' });
        await expect(toggle).toBeChecked();
        await expect(toggle).toHaveAccessibleDescription(
            'Shown in the filters',
        );

        hidden = { projectId: projects[0].id, name: 'staging' };
        await toggle.click();
        await expect(toggle).not.toBeChecked();
        await expect(toggle).toHaveAccessibleDescription(
            'Hidden from the filters',
        );
        await expect(toggle).toBeFocused();

        await page.reload();
        await expect(toggle).not.toBeChecked();

        await toggle.click();
        await expect(toggle).toBeChecked();
        // The switch moves before the answer. A reload cancels the request.
        await page.waitForLoadState('networkidle');
        await page.reload();
        await expect(toggle).toBeChecked();
        hidden = null;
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
        await openAdvanced(page);
        await expect(main.getByLabel('Use the default rules')).toBeDisabled();
        await expect(main.getByRole('button', { name: /^Save/ })).toHaveCount(
            0,
        );
        await expect(main.getByLabel('Extra key words')).toBeDisabled();
        await expect(
            main.getByRole('button', { name: 'Add the word' }),
        ).toHaveCount(0);
        const production = main.getByRole('switch', { name: 'production' });
        await expect(production).toBeChecked();
        await expect(production).toBeDisabled();
        await expect(
            main.getByRole('button', { name: 'Delete the project' }),
        ).toHaveCount(0);
        await checkEveryViewport(page, 'project-settings-read-only');
    });
});
