import { expect, test } from '@playwright/test';

import { checkEveryViewport, fixtures, logInOnce } from '../fixtures';

test.describe('projects page', () => {
    test('shows each project with its counts, and New project', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        await logInOnce(page, users.owner);
        await page.goto('/projects');

        await expect(
            page.getByRole('heading', { level: 1, name: 'Projects' }),
        ).toBeVisible();
        await expect(
            page.getByRole('main').getByRole('link', { name: 'New project' }),
        ).toHaveAttribute('href', /\/projects\/create$/);

        const cards = page.getByRole('main').getByRole('listitem');
        await expect(cards).toHaveCount(projects.length);

        for (const project of projects) {
            const card = cards.filter({
                has: page.getByRole('heading', {
                    level: 2,
                    name: project.name,
                }),
            });
            await expect(
                card.getByRole('link', { name: project.name, exact: true }),
            ).toHaveAttribute(
                'href',
                new RegExp(`/projects/${project.id}/issues$`),
            );
            await expect(card.getByText(/^[\d,.K]+ unresolved$/)).toBeVisible();
            await expect(
                card.getByText(/^[\d,.K]+ events? in 24 hours$/),
            ).toBeVisible();
            await expect(card.getByRole('img')).toHaveAccessibleName(
                /in the last 24 hours/,
            );
            await expect(card.getByText('Last event')).toBeAttached();
        }

        // QA-a11y-7: the unresolved count passes axe color-contrast in
        // light and dark mode.
        await checkEveryViewport(page, 'projects-index');
    });

    test('shows the projects in one column at 360 px', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.setViewportSize({ width: 360, height: 800 });
        await page.goto('/projects');

        const cards = page.getByRole('main').getByRole('listitem');
        await expect(cards.first()).toBeVisible();
        const boxes = await cards.evaluateAll((items) =>
            items.map((item) => item.getBoundingClientRect().x),
        );
        expect(new Set(boxes).size).toBe(1);
    });

    test('a member sees no New project button', async ({ page }) => {
        await logInOnce(page, fixtures().users.member);
        await page.goto('/projects');

        await expect(
            page.getByRole('heading', { level: 1, name: 'Projects' }),
        ).toBeVisible();
        await expect(
            page.getByRole('main').getByRole('listitem').first(),
        ).toBeVisible();
        await expect(
            page.getByRole('link', { name: 'New project' }),
        ).toHaveCount(0);
    });

    test('with no project, Create a project opens the form', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.noProjects);
        await page.goto('/projects');

        await expect(
            page.getByRole('heading', { level: 1, name: 'Projects' }),
        ).toBeVisible();
        await expect(page.getByText('No projects yet.')).toBeVisible();
        // One primary action: the empty state has it, not the header.
        await expect(
            page.getByRole('link', { name: 'New project' }),
        ).toHaveCount(0);

        await checkEveryViewport(page, 'projects-index-empty');

        await page.getByRole('link', { name: 'Create a project' }).click();
        await expect(page).toHaveURL(/\/projects\/create$/);
    });
});
