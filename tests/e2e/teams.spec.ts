import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    createProject,
    deleteProject,
    fixtures,
    logIn,
    openMembers,
    type E2eProject,
} from './fixtures';

const TEAM = 'Payments';

/** The project that the test made. afterEach deletes it (B-037). */
let created: E2eProject | null = null;

/** The row of the team on the members page. */
function teamRow(page: Page) {
    return page
        .getByRole('list', { name: 'Teams' })
        .getByRole('listitem')
        .filter({ hasText: TEAM });
}

/** The link of the project on the projects page. */
async function projectLink(page: Page, project: E2eProject) {
    await page.goto('/projects');
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();

    return page.getByRole('main').getByRole('link', { name: project.name });
}

test.describe('access to a project by team', () => {
    test.afterEach(async ({ page }) => {
        if (created) {
            await deleteProject(page, created);
            created = null;
        }

        await openMembers(page);

        if ((await teamRow(page).count()) > 0) {
            await teamRow(page)
                .getByRole('button', { name: `Delete the team ${TEAM}` })
                .click();
            await page
                .getByRole('alertdialog')
                .getByRole('button', { name: 'Delete the team' })
                .click();
            await expect(teamRow(page)).toHaveCount(0);
        }
    });

    test('a restricted project is only for its team', async ({
        page: owner,
        browser,
    }) => {
        const { users } = fixtures();
        await logIn(owner, users.owner);
        const project = await createProject(owner, 'Team Checkout', 'node');
        created = project;
        const context = await browser.newContext();
        const member = await context.newPage();
        await logIn(member, users.member);

        // A new project is for each member.
        await expect(await projectLink(member, project)).toBeVisible();

        // A new team has no people.
        await openMembers(owner);
        await owner.getByRole('button', { name: 'Make a team' }).click();
        await owner.getByRole('dialog').getByLabel('Name').fill(TEAM);
        await checkEveryViewport(owner, 'team-dialog');
        await owner.getByRole('button', { name: 'Make the team' }).click();
        await expect(teamRow(owner)).toContainText('No people yet.');

        // The restriction hides the project from the member.
        await owner.goto(`/projects/${project.id}/settings`);
        const access = owner.getByRole('region', {
            name: 'Who can see this project',
        });
        await access.getByLabel('Only some teams can see this project').check();
        await access.getByRole('checkbox', { name: TEAM }).check();
        await checkEveryViewport(owner, 'project-access');
        await access.getByRole('button', { name: 'Save the access' }).click();
        await expect(owner.getByText('Project access saved.')).toBeVisible();
        await expect(await projectLink(member, project)).toHaveCount(0);
        const closed = await member.goto(`/projects/${project.id}/issues`);
        expect(closed?.status()).toBe(404);

        // The member joins the team, and the project comes back.
        await openMembers(owner);
        await teamRow(owner)
            .getByRole('button', { name: `Edit the team ${TEAM}` })
            .click();
        await owner
            .getByRole('dialog')
            .getByRole('checkbox', { name: users.member.name })
            .check();
        await owner.getByRole('button', { name: 'Save the team' }).click();
        await expect(teamRow(owner)).toContainText(users.member.name);
        await expect(teamRow(owner)).toContainText(
            `Restricted projects: ${project.name}`,
        );
        await checkEveryViewport(owner, 'teams');
        await expect(await projectLink(member, project)).toBeVisible();

        await context.close();
    });
});
