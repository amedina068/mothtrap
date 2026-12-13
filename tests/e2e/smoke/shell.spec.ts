import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logIn,
    logInOnce,
} from '../fixtures';

test.describe('login page', () => {
    test('shows every item of the old login page', async ({ page }) => {
        await page.goto('/login');

        await expect(
            page.getByRole('heading', { level: 1, name: 'Log in' }),
        ).toBeVisible();
        await expect(page.getByLabel('Email address')).toBeVisible();
        await expect(
            page.getByLabel('Password', { exact: true }),
        ).toBeVisible();
        await expect(
            page.getByRole('checkbox', { name: 'Remember me' }),
        ).toBeVisible();
        await expect(
            page.getByRole('link', { name: 'Forgot your password?' }),
        ).toHaveAttribute('href', /\/forgot-password$/);
        await expect(
            page.getByRole('button', { name: 'Log in' }),
        ).toBeEnabled();

        await checkEveryViewport(page, 'login');
    });

    test('shows the error under the email field and disables the button in flight', async ({
        page,
    }) => {
        let release: () => void = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));

        await page.route('**/login', async (route) => {
            if (route.request().method() === 'POST') {
                await held;
            }

            await route.continue();
        });

        // An unknown email, so the failed attempts never throttle a
        // fixture user.
        await page.goto('/login');
        await page.getByLabel('Email address').fill('nobody@example.com');
        await page
            .getByLabel('Password', { exact: true })
            .fill('wrong-password');
        await page.getByRole('button', { name: 'Log in' }).click();

        await expect(
            page.getByRole('button', { name: 'Log in' }),
        ).toBeDisabled();
        release();

        const email = page.getByLabel('Email address');
        await expect(email).toHaveAttribute('aria-invalid', 'true');
        await expect(email).toHaveAccessibleDescription(
            /These credentials do not match our records/,
        );
        await expect(
            page.getByRole('button', { name: 'Log in' }),
        ).toBeEnabled();
        await expectNoAxeViolations(page);
    });

    test('shows the status message after a password reset', async ({
        page,
    }, testInfo) => {
        const { password, users } = fixtures();
        const user = users.resets[testInfo.retry];

        await page.goto('/login');
        const xsrf = (await page.context().cookies()).find(
            (cookie) => cookie.name === 'XSRF-TOKEN',
        );
        expect(xsrf).toBeDefined();

        const response = await page.request.post('/reset-password', {
            headers: { 'X-XSRF-TOKEN': decodeURIComponent(xsrf!.value) },
            form: {
                token: user.token,
                email: user.email,
                password,
                password_confirmation: password,
            },
            maxRedirects: 0,
        });
        expect(response.status()).toBe(302);

        await page.goto('/login');
        await expect(page.getByRole('status')).toHaveText(
            /Your password has been reset/,
        );
        await expectNoAxeViolations(page);
    });
});

/** Signed-in pages with a React page or the "not ready" text in the shell. */
function signedInPages(): string[] {
    return [
        '/projects',
        `/projects/${fixtures().projects[0].id}/issues`,
        '/members',
        '/settings/profile',
    ];
}

function mainNav(page: Page) {
    return page.getByRole('navigation', { name: 'Main' });
}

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

        await page.getByRole('button', { name: users.owner.name }).click();
        await page.getByRole('menuitem', { name: 'Log out' }).click();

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

    test('the skip link is the first Tab stop and moves the focus to main', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);

        for (const path of signedInPages()) {
            await page.goto(path);
            // The page mounts after its lazy chunk loads.
            await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
            await page.keyboard.press('Tab');

            const skip = page.getByRole('link', {
                name: 'Skip to main content',
            });
            await expect(skip, path).toBeFocused();
            await expect(skip, path).toBeVisible();
            const box = await skip.boundingBox();
            expect(box!.height, path).toBeGreaterThanOrEqual(40);

            await page.keyboard.press('Enter');
            await expect(page.getByRole('main'), path).toBeFocused();
        }

        await page.keyboard.press('Shift+Tab');
        await expectNoAxeViolations(page);
    });

    test('moves the focus to the h1 after a navigation', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects');

        await mainNav(page).getByRole('link', { name: 'Members' }).click();
        await expect(page).toHaveURL(/\/members$/);
        await expect(page.getByRole('heading', { level: 1 })).toBeFocused();

        await mainNav(page).getByRole('link', { name: 'Projects' }).click();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Projects' }),
        ).toBeFocused();
    });

    test('the page title ends with rustybar', async ({ page }) => {
        await page.goto('/login');
        await expect(page).toHaveTitle('Log in - rustybar');

        await logInOnce(page, fixtures().users.owner);
        await page.goto('/projects');
        await expect(page).toHaveTitle('Projects - rustybar');
    });

    test('the page content starts at the same x position on every page', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);

        for (const width of [360, 1280]) {
            await page.setViewportSize({ width, height: 800 });
            const edges = new Map<string, number>();

            for (const path of signedInPages()) {
                await page.goto(path);
                const box = await page
                    .getByRole('heading', { level: 1 })
                    .boundingBox();
                edges.set(path, box!.x);
            }

            expect(
                new Set(edges.values()).size,
                JSON.stringify([...edges]),
            ).toBe(1);
        }
    });

    test('the account pages use the shell and the name Account', async ({
        page,
    }) => {
        const { users } = fixtures();
        await logInOnce(page, users.owner);
        await page.goto('/projects');

        await page.getByRole('button', { name: users.owner.name }).click();
        await page.getByRole('menuitem', { name: 'Profile' }).click();
        await expect(page).toHaveURL(/\/settings\/profile$/);

        await expect(
            page.getByRole('link', { name: 'rustybar', exact: true }),
        ).toBeVisible();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Profile' }),
        ).toBeFocused();
        await expect(
            page.getByRole('heading', { name: 'Account' }),
        ).toHaveCount(0);

        const account = page.getByRole('navigation', { name: 'Account' });
        await account.getByRole('link', { name: 'Appearance' }).click();
        await expect(page).toHaveURL(/\/settings\/appearance$/);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Appearance' }),
        ).toBeFocused();
        await expect(
            account.getByRole('link', { name: 'Appearance' }),
        ).toHaveAttribute('aria-current', 'page');

        const trail = page.getByRole('navigation', { name: 'Breadcrumb' });
        await expect(
            trail.getByRole('link', { name: 'Account' }),
        ).toBeVisible();
        await expect(trail.getByText('Appearance')).toHaveAttribute(
            'aria-current',
            'page',
        );
        await expect(page.getByRole('main')).not.toContainText(
            /secure area|caution/i,
        );

        await checkEveryViewport(page, 'account');
    });

    test('a long breadcrumb shortens with an ellipsis at 360 px', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.setViewportSize({ width: 360, height: 800 });
        await page.goto('/settings/appearance');

        const account = page
            .getByRole('navigation', { name: 'Breadcrumb' })
            .getByRole('link', { name: 'Account' });
        const box = await account.boundingBox();
        expect(box!.height, 'breadcrumb touch target').toBeGreaterThanOrEqual(
            40,
        );

        const current = page
            .getByRole('navigation', { name: 'Breadcrumb' })
            .locator('[aria-current="page"]');
        await current.evaluate((node) => {
            node.textContent = 'A very long page name '.repeat(8);
        });

        expect(
            await current.evaluate(
                (node) => node.scrollWidth > node.clientWidth,
            ),
        ).toBe(true);
        expect(
            await page.evaluate(() => document.documentElement.scrollWidth),
        ).toBe(360);
    });
});
