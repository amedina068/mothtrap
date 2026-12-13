import { expect, test, type Page, type Route } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from './fixtures';

function issuesPath(): string {
    const project = fixtures().projects.find(
        (item) => item.name === 'Storefront',
    );

    if (!project) {
        throw new Error('The e2e seed has no Storefront project.');
    }

    return `/projects/${project.id}/issues`;
}

/** Opens the list and waits for the h1. */
async function openIssues(page: Page, search = ''): Promise<void> {
    await page.goto(`${issuesPath()}${search}`);
    await expect(
        page.getByRole('heading', { level: 1, name: 'Issues' }),
    ).toBeVisible();
}

function searchBox(page: Page) {
    return page.getByRole('searchbox', {
        name: 'Search the title and the culprit',
    });
}

function isRowsReload(route: Route): boolean {
    return (
        route.request().headers()['x-inertia-partial-data'] === 'issues' &&
        route.request().url().includes('query=')
    );
}

test.describe('issue filters', () => {
    test.beforeEach(async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
    });

    test('loses no key when the user types during a slow reload', async ({
        page,
    }) => {
        test.slow();
        await openIssues(page);

        let release: () => void = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));
        await page.route('**/issues?*', async (route) => {
            if (isRowsReload(route)) {
                await held;
            }

            await route.continue().catch(() => {
                // Inertia cancels a reload when the next search starts.
            });
        });

        // QA-non-technical-1 and QA-non-technical-6.
        await expect(searchBox(page)).toHaveAttribute(
            'placeholder',
            'Search the title and the culprit (the function or file of the error)',
        );

        const reload = page.waitForRequest(
            (request) =>
                request.url().includes('query=MaxAttempt') &&
                request.headers()['x-inertia-partial-data'] === 'issues',
        );
        await searchBox(page).pressSequentially('MaxAttempt');
        await reload;

        // UX-2: the old rows stay, and the reload is announced politely.
        await expect(
            page.getByRole('status').filter({ hasText: 'Loading the issues' }),
        ).toBeVisible();
        await expect(page.getByRole('table')).toBeVisible();

        await searchBox(page).pressSequentially('sExceededE', { delay: 40 });
        release();

        await expect(searchBox(page)).toHaveValue('MaxAttemptsExceededE');
        await expect(page).toHaveURL(/\/issues\?query=MaxAttemptsExceededE$/);
        await expect(
            page.getByRole('link', {
                name: /^Illuminate\\Queue\\MaxAttemptsExceededException/,
            }),
        ).toBeVisible();
        await expect(page.getByRole('table').getByRole('row')).toHaveCount(2);
        await expect(
            page.getByRole('status').filter({ hasText: 'Loading the issues' }),
        ).toHaveCount(0);
    });

    test('filters by level, then removes the chip and keeps the focus', async ({
        page,
    }) => {
        await openIssues(page);

        await page.getByLabel('Level').selectOption('fatal');

        await expect(page).toHaveURL(/\/issues\?level=fatal$/);
        const table = page.getByRole('table');
        await expect(
            table.getByRole('link', { name: /^RedisException/ }),
        ).toBeVisible();
        await expect(
            table.getByRole('link', {
                name: 'RuntimeException: trace with 12 system frames',
            }),
        ).toHaveCount(0);

        // UX-1: each chip has a remove button with a label.
        await page
            .getByRole('button', { name: 'Remove the filter level: fatal' })
            .click();

        await expect(page).toHaveURL(/\/issues$/);
        await expect(page.getByLabel('Level')).toHaveValue('');
        await expect(searchBox(page)).toBeFocused();
    });

    test('filters by environment and by release from the loaded choices', async ({
        page,
    }) => {
        await openIssues(page);

        const environment = page.getByLabel('Environment');
        await expect(environment).toBeEnabled();
        await environment.selectOption('staging');
        await expect(page).toHaveURL(/\/issues\?environment=staging$/);

        await page.getByRole('button', { name: 'Release All releases' }).click();
        await page.getByRole('option', { name: '2026.12.1' }).click();

        await expect(page).toHaveURL(
            /\/issues\?environment=staging&release=2026\.12\.1$/,
        );
        await expect(
            page.getByRole('button', { name: 'Release 2026.12.1' }),
        ).toBeVisible();
        await expect(
            page.getByRole('button', {
                name: 'Remove the filter release: 2026.12.1',
            }),
        ).toBeVisible();

        await page.getByRole('button', { name: 'Clear the filters' }).click();
        await expect(page).toHaveURL(/\/issues$/);
        await expect(
            page.getByRole('list', { name: 'Active filters' }),
        ).toHaveCount(0);
    });

    test('shows a chip for each tag, says that 3 is the limit, and removes a tag', async ({
        page,
    }) => {
        test.slow();
        await openIssues(
            page,
            '?tag[]=server_name:web-1&tag[]=environment:production&tag[]=release:2026.12.1',
        );

        const chips = page.getByRole('list', { name: 'Active filters' });
        await expect(chips.getByRole('listitem')).toHaveCount(3);
        await expect(
            page.getByText('You can filter by 3 tags at most.'),
        ).toBeVisible();

        await checkEveryViewport(page, 'issues-filters-tags');
        await page.setViewportSize({ width: 1280, height: 800 });

        await page
            .getByRole('button', {
                name: 'Remove the tag filter server_name: web-1',
            })
            .click();

        // The server sends the URL back as `tag[0]`, `tag[1]`, encoded.
        await expect
            .poll(() =>
                [...new URL(page.url()).searchParams.values()].join(' '),
            )
            .toBe('environment:production release:2026.12.1');
        await expect(chips.getByRole('listitem')).toHaveCount(2);
        await expect(
            page.getByRole('button', {
                name: 'Remove the tag filter environment: production',
            }),
        ).toBeFocused();
        await expect(
            page.getByText('You can filter by 3 tags at most.'),
        ).toHaveCount(0);
    });

    test('shows "No issue matches these filters." for a tag that no issue has', async ({
        page,
    }) => {
        await openIssues(page, '?tag[]=server_name:no-such-server');

        await expect(
            page.getByText('No issue matches these filters.'),
        ).toBeVisible();
        await expect(
            page.getByRole('button', {
                name: 'Remove the tag filter server_name: no-such-server',
            }),
        ).toBeVisible();
    });

    test('shows a toast that names a filter that is not valid', async ({
        page,
    }) => {
        // QA-ux-1, option (b): the server redirects and flashes a warning.
        await page.goto(`${issuesPath()}?status=closed`);

        await expect(page).toHaveURL(/\/issues$/);
        await expect(
            page.getByText(
                'The status filter is not valid. The list shows the unresolved issues.',
            ),
        ).toBeVisible();
    });

    test('shows a retry, not an endless skeleton, when the choices do not load', async ({
        page,
    }) => {
        let rescue = true;

        await page.route('**/issues*', async (route) => {
            const partial = route.request().headers()['x-inertia-partial-data'];

            if (!rescue || !partial?.includes('filters_options')) {
                await route.continue();

                return;
            }

            const response = await route.fetch();
            const body = await response.json();
            delete body.props.filters_options;
            body.rescuedProps = [
                ...(body.rescuedProps ?? []),
                'filters_options',
            ];
            await route.fulfill({ response, json: body });
        });

        await openIssues(page);

        const message = page.getByRole('status').filter({
            hasText: 'The environment and release choices did not load.',
        });
        await expect(message).toBeVisible();
        await expect(page.getByLabel('Environment')).toBeDisabled();
        await expect(page.getByLabel('Level')).toBeEnabled();
        await expectNoAxeViolations(page);

        rescue = false;
        await message.getByRole('button', { name: 'Try again' }).click();

        await expect(message).toHaveCount(0);
        await expect(page.getByLabel('Environment')).toBeEnabled();
        await expect(
            page.getByLabel('Environment').getByRole('option', {
                name: 'staging',
            }),
        ).toHaveCount(1);
    });

    test('moves the filters into a sheet at 360 px', async ({ browser }) => {
        const context = await browser.newContext({
            viewport: { width: 360, height: 740 },
            hasTouch: true,
            isMobile: true,
        });

        try {
            const page = await context.newPage();
            await logInOnce(page, fixtures().users.owner);
            await openIssues(page);

            await expect(page.getByLabel('Level')).toHaveCount(0);
            await page.getByRole('button', { name: 'Filters' }).click();

            const sheet = page.getByRole('dialog', { name: 'Filters' });
            await expect(sheet).toBeVisible();
            await sheet.getByLabel('Level').selectOption('error');
            await expect(page).toHaveURL(/\/issues\?level=error$/);
            await expectNoAxeViolations(page);

            await sheet
                .getByRole('button', { name: 'Show the issues' })
                .click();
            await expect(sheet).toHaveCount(0);
            await expect(
                page.getByRole('button', { name: 'Filters 1 active' }),
            ).toBeVisible();

            // The chip remove button is a 40 px touch target.
            const remove = page.getByRole('button', {
                name: 'Remove the filter level: error',
            });
            const box = await remove.boundingBox();
            expect(box!.height).toBeGreaterThanOrEqual(40);
            expect(box!.width).toBeGreaterThanOrEqual(40);

            expect(
                await page.evaluate(
                    () => document.documentElement.scrollWidth,
                ),
            ).toBe(360);
        } finally {
            await context.close();
        }
    });
});
