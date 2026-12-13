import {
    checkEveryViewport,
    expect,
    fixtures,
    logIn,
    logInOnce,
    test,
} from '../fixtures';

test.describe('shell', () => {
    test('logs in, opens Projects and logs out', async ({ page }) => {
        const { users, projects } = fixtures();
        let logoutRequests = 0;

        page.on('request', (request) => {
            if (
                request.method() === 'POST' &&
                new URL(request.url()).pathname === '/logout'
            ) {
                logoutRequests++;
            }
        });

        await logIn(page, users.owner);

        await expect(page.getByRole('banner')).toBeVisible();
        await expect(page.getByRole('main')).toBeVisible();
        await page
            .getByRole('navigation', { name: 'Main' })
            .getByRole('link', { name: 'Projects' })
            .click();

        await expect(page).toHaveURL(/\/projects$/);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Projects' }),
        ).toBeVisible();

        for (const project of projects) {
            await expect(
                page
                    .getByRole('main')
                    .getByRole('link', { name: project.name }),
            ).toHaveAttribute(
                'href',
                new RegExp(`/projects/${project.id}/issues$`),
            );
        }

        await checkEveryViewport(page, 'projects');

        await page.getByRole('button', { name: 'Log out' }).click();

        await expect(page).toHaveURL(/\/login$/);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Log in' }),
        ).toBeVisible();
        expect(logoutRequests).toBe(1);

        await page.goto('/projects');
        await expect(page).toHaveURL(/\/login$/);
    });

    test('Projects shows the empty state', async ({ page }) => {
        await logInOnce(page, fixtures().users.noProjects);
        await page.goto('/projects');

        await expect(
            page.getByRole('heading', { level: 1, name: 'Projects' }),
        ).toBeVisible();
        await expect(page.getByText('No projects yet.')).toBeVisible();

        await checkEveryViewport(page, 'projects-empty');
    });
});
