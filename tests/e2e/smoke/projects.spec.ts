import { expect, test, type Page, type Route } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from '../fixtures';

/** Sends each partial reload of the deferred `stats` prop to `handle`. */
async function routeStats(
    page: Page,
    handle: (route: Route) => Promise<void>,
): Promise<void> {
    await page.route('**/projects', async (route) => {
        const only = await route
            .request()
            .headerValue('x-inertia-partial-data');

        if (only?.split(',').includes('stats')) {
            await handle(route);
        } else {
            await route.continue();
        }
    });
}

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

    test('shows the names first and a skeleton while the counts load', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        let release: () => void = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));
        await routeStats(page, async (route) => {
            await held;
            await route.continue();
        });

        await logInOnce(page, users.owner);
        await page.goto('/projects');

        const main = page.getByRole('main');
        await expect(
            main
                .getByRole('status')
                .filter({ hasText: 'Loading the project counts' }),
        ).toBeAttached();
        for (const project of projects) {
            await expect(
                main.getByRole('link', { name: project.name, exact: true }),
            ).toBeVisible();
        }
        await expect(main.getByText(/ unresolved$/)).toHaveCount(0);
        await expectNoAxeViolations(page);

        release();
        await expect(main.getByText(/ unresolved$/)).toHaveCount(
            projects.length,
        );
    });

    test('shows an error with Try again when the counts fail', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        // The server rescues a failed deferred prop: the response has no
        // `stats` and names it in `rescuedProps`.
        await routeStats(page, async (route) => {
            const response = await route.fetch();
            const body = await response.json();
            delete body.props.stats;
            body.rescuedProps = ['stats'];
            await route.fulfill({ response, json: body });
        });

        await logInOnce(page, users.owner);
        await page.goto('/projects');

        const main = page.getByRole('main');
        await expect(main.getByRole('alert')).toContainText(
            'The project counts did not load.',
        );
        for (const project of projects) {
            await expect(
                main.getByRole('link', { name: project.name, exact: true }),
            ).toBeVisible();
        }
        await expectNoAxeViolations(page);

        await page.unrouteAll({ behavior: 'wait' });
        await main.getByRole('button', { name: 'Try again' }).click();
        await expect(main.getByRole('alert')).toHaveCount(0);
        await expect(main.getByText(/ unresolved$/)).toHaveCount(
            projects.length,
        );
    });

    test('shows an error with Try again when the network fails', async ({
        page,
    }) => {
        const { users, projects } = fixtures();
        await logInOnce(page, users.owner);
        await routeStats(page, (route) => route.abort('internetdisconnected'));
        await page.goto('/projects');

        const main = page.getByRole('main');
        const alert = main.getByRole('alert');
        const toasts = page
            .getByRole('listitem')
            .filter({ hasText: 'The connection failed.' });
        await expect(alert).toContainText('The project counts did not load.');
        await expect(main.getByText('Loading the project counts')).toHaveCount(
            0,
        );
        await expect(toasts).toHaveCount(1);

        // The retry fails too: the error stays, and the page has one toast.
        await alert.getByRole('button', { name: 'Try again' }).click();
        await expect(
            alert.getByRole('button', { name: 'Try again' }),
        ).not.toHaveAttribute('aria-busy', 'true');
        await expect(alert).toBeVisible();
        await expect(toasts).toHaveCount(1);
        await expectNoAxeViolations(page);

        // The retry loads the missing part only.
        await page.unrouteAll({ behavior: 'wait' });
        const loaded: (string | undefined)[] = [];
        page.on('request', (request) => {
            if (new URL(request.url()).pathname === '/projects') {
                loaded.push(request.headers()['x-inertia-partial-data']);
            }
        });
        await alert.getByRole('button', { name: 'Try again' }).click();
        await expect(main.getByText(/ unresolved$/)).toHaveCount(
            projects.length,
        );
        await expect(alert).toHaveCount(0);
        expect(loaded).toEqual(['stats']);
    });
});
