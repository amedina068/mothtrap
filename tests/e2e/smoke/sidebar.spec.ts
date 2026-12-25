import { expect, test, type Page } from '@playwright/test';

import {
    COLOR_SCHEMES,
    expectMenuAxeClean,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
    setColorScheme,
} from '../fixtures';

const PROJECT_PAGES = [
    ['Issues', 'issues'],
    ['Releases', 'releases'],
    ['Alerts', 'alerts'],
    ['Keys', 'keys'],
    ['Settings', 'settings'],
] as const;

function mainNav(page: Page) {
    return page.getByRole('navigation', { name: 'Main' });
}

function menuButton(page: Page) {
    return page.getByRole('button', { name: 'Menu', exact: true });
}

test.describe('sidebar', () => {
    test('shows the logo, the organization nav and the current page', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects');

        await expect(
            page.getByRole('link', { name: 'Mothtrap', exact: true }),
        ).toHaveAttribute('href', /\/projects$/);

        const nav = mainNav(page);
        await expect(
            nav.getByRole('link', { name: 'Projects' }),
        ).toHaveAttribute('aria-current', 'page');

        for (const [name, path] of [
            ['Members', '/members'],
            ['Channels', '/channels'],
        ]) {
            const link = nav.getByRole('link', { name });
            await expect(link).toHaveAttribute('href', new RegExp(`${path}$`));
            await expect(link).not.toHaveAttribute('aria-current');
        }

        const favicon = await page.request.get('/favicon.svg');
        expect(await favicon.text()).toContain('<title>Mothtrap</title>');
    });

    test('collapses to icons and opens again', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects');

        const sidebar = page.locator('[data-slot="sidebar"]');
        await expect(menuButton(page)).toHaveAttribute('aria-expanded', 'true');

        await menuButton(page).click();
        await expect(sidebar).toHaveAttribute('data-state', 'collapsed');
        await expect(menuButton(page)).toHaveAttribute(
            'aria-expanded',
            'false',
        );
        await expectNoAxeViolations(page);

        await menuButton(page).click();
        await expect(sidebar).toHaveAttribute('data-state', 'expanded');
    });

    test('switches the project and shows the project nav', async ({ page }) => {
        const { users, projects } = fixtures();
        const target = projects[1];

        await logInOnce(page, users.owner);
        await page.goto('/projects');

        await page.getByRole('button', { name: 'Choose a project' }).click();
        const menu = page.getByRole('menu');
        for (const project of projects) {
            await expect(
                menu.getByRole('menuitem', { name: project.name }),
            ).toBeVisible();
        }
        await expect(
            menu.getByRole('menuitem', { name: 'New project' }),
        ).toHaveAttribute('href', /\/projects\/create$/);
        await expectMenuAxeClean(page);

        await menu.getByRole('menuitem', { name: target.name }).click();
        await expect(page).toHaveURL(
            new RegExp(`/projects/${target.id}/issues$`),
        );

        // The project pages come in later slices, so check the project
        // nav on an organization page. It shows the last project.
        await page.goto('/projects');
        await expect(
            page.getByRole('button', {
                name: `Current project: ${target.name}`,
            }),
        ).toBeVisible();

        for (const [name, path] of PROJECT_PAGES) {
            await expect(
                mainNav(page).getByRole('link', { name, exact: true }),
            ).toHaveAttribute(
                'href',
                new RegExp(`/projects/${target.id}/${path}$`),
            );
        }

        // The project has issues, so the keys page has the guide.
        await expect(
            mainNav(page).getByRole('link', { name: 'Setup guide' }),
        ).toHaveCount(0);
        await page.goto(`/projects/${target.id}/keys`);
        await page
            .getByRole('main')
            .getByRole('link', { name: 'setup guide' })
            .click();
        await expect(
            mainNav(page).getByRole('link', { name: 'Setup guide' }),
        ).toHaveAttribute('aria-current', 'page');
    });

    test('shows the user menu', async ({ page }) => {
        const { owner } = fixtures().users;

        await logInOnce(page, owner);
        await page.goto('/projects');

        await page.getByRole('button', { name: owner.name }).click();
        const menu = page.getByRole('menu');
        await expect(menu.getByText(owner.email)).toBeVisible();
        await expect(
            menu.getByRole('menuitem', { name: 'Profile' }),
        ).toHaveAttribute('href', /\/settings\/profile$/);
        await expect(
            menu.getByRole('menuitem', { name: 'Appearance' }),
        ).toHaveCount(0);
        await expect(
            menu.getByRole('menuitem', { name: 'Log out' }),
        ).toBeVisible();
        await expectMenuAxeClean(page);
    });

    test('the switcher shows an empty state when the organization has no project', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.noProjects);
        await page.goto('/projects');

        await page.getByRole('button', { name: 'Choose a project' }).click();
        const menu = page.getByRole('menu');
        await expect(menu.getByText('No projects yet.')).toBeVisible();
        await expect(
            menu.getByRole('menuitem', { name: 'New project' }),
        ).toBeVisible();
        await expectMenuAxeClean(page);
    });

    test('a member cannot create a project from the switcher', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.member);
        await page.goto('/projects');

        await page.getByRole('button', { name: 'Choose a project' }).click();
        await expect(page.getByRole('menu')).toBeVisible();
        await expect(
            page.getByRole('menuitem', { name: 'New project' }),
        ).toHaveCount(0);
    });

    test('at 360 px the menu is a sheet that traps focus and switches the project', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        const target = projects[0];

        await logInOnce(page, users.owner);
        await page.setViewportSize({ width: 360, height: 800 });
        await page.goto('/projects');

        await expect(mainNav(page)).toBeHidden();
        await expect(menuButton(page)).toHaveAttribute(
            'aria-expanded',
            'false',
        );

        await menuButton(page).focus();
        await page.keyboard.press('Enter');
        const sheet = page.getByRole('dialog', { name: 'Navigation' });
        await expect(sheet).toBeVisible();
        await expect(
            sheet.getByRole('navigation', { name: 'Main' }),
        ).toBeVisible();

        for (let step = 0; step < 15; step++) {
            await page.keyboard.press('Tab');
            expect(
                await page.evaluate(
                    () => !!document.activeElement?.closest('[role="dialog"]'),
                ),
                'focus stays in the sheet',
            ).toBe(true);
        }

        for (const colorScheme of COLOR_SCHEMES) {
            await setColorScheme(page, colorScheme);
            await expectNoAxeViolations(page);
            await page.screenshot({
                path: `test-results/screenshots/sidebar-sheet-360-${colorScheme}.png`,
            });
        }
        await setColorScheme(page, 'light');

        await page.keyboard.press('Escape');
        await expect(sheet).toBeHidden();
        await expect(menuButton(page)).toBeFocused();

        await menuButton(page).click();
        await sheet.getByRole('button', { name: /project/ }).click();
        await page
            .getByRole('menu')
            .getByRole('menuitem', { name: target.name })
            .click();
        await expect(page).toHaveURL(
            new RegExp(`/projects/${target.id}/issues$`),
        );
    });
});
