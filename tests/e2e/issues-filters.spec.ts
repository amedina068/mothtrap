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
        name: 'Search errors, users or URLs',
    });
}

/**
 * Holds each rows reload whose URL matches until the returned function
 * runs. Other requests go on.
 */
async function holdRowsReload(
    page: Page,
    matches: (url: string) => boolean,
): Promise<() => void> {
    let release: () => void = () => {};
    const held = new Promise<void>((resolve) => (release = resolve));

    await page.route('**/issues?*', async (route) => {
        const request = route.request();

        if (
            request.headers()['x-inertia-partial-data'] === 'issues' &&
            matches(request.url())
        ) {
            await held;
        }

        await route.continue().catch(() => {
            // Inertia cancels a reload when the next visit starts.
        });
    });

    return release;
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
            'Search errors, users or URLs',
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
                name: /^App\\Jobs\\SendInvoiceEmail has been attempted/,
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

        await page.getByLabel('Level', { exact: true }).selectOption('fatal');

        await expect(page).toHaveURL(/\/issues\?level=fatal$/);
        const table = page.getByRole('table');
        await expect(
            table.getByRole('link', { name: /^read error on connection/ }),
        ).toBeVisible();
        await expect(
            table.getByRole('link', {
                name: 'trace with 12 system frames',
            }),
        ).toHaveCount(0);

        // UX-1: each chip has a remove button with a label.
        await page
            .getByRole('button', { name: 'Remove the filter level: fatal' })
            .click();

        await expect(page).toHaveURL(/\/issues$/);
        await expect(page.getByLabel('Level', { exact: true })).toHaveValue('');
        await expect(searchBox(page)).toBeFocused();
    });

    test('filters by environment and by release from the loaded choices', async ({
        page,
    }) => {
        await openIssues(page);

        const environment = page.getByLabel('Environment', { exact: true });
        await expect(environment).toBeEnabled();
        await environment.selectOption('staging');
        await expect(page).toHaveURL(/\/issues\?environment=staging$/);

        await page
            .getByRole('button', { name: 'Release All releases' })
            .click();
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

    test('takes a tag and a user from the search field with the keyboard', async ({
        page,
    }) => {
        test.slow();
        await openIssues(page);
        await page.keyboard.press('/');
        await expect(searchBox(page)).toBeFocused();

        await searchBox(page).pressSequentially('server_name:web-1');
        await expect(page.getByText('Press Enter to filter.')).toBeVisible();
        await searchBox(page).press('Enter');

        await expect(
            page.getByRole('button', {
                name: 'Remove the tag filter server_name: web-1',
            }),
        ).toBeVisible();
        await expect(searchBox(page)).toHaveValue('');
        await expect(page.getByRole('table')).toBeVisible();

        await searchBox(page).fill('user:nobody@example.com');
        await searchBox(page).press('Enter');

        await expect(page).toHaveURL(/user=nobody(%40|@)example\.com/);
        await expect(
            page.getByText('No issue matches all these filters.'),
        ).toBeVisible();
        await expect(
            page.getByRole('button', {
                name: 'Remove user: nobody@example.com',
            }),
        ).toBeVisible();

        await page
            .getByRole('button', {
                name: 'Remove the filter user: nobody@example.com',
            })
            .click();
        await page.getByLabel('Assignee', { exact: true }).selectOption('none');
        await expect(page).toHaveURL(/assignee=none/);
        await page.getByLabel('Last seen', { exact: true }).selectOption('14d');
        await expect(page).toHaveURL(/seen=14d/);

        await checkEveryViewport(page, 'issues-search');
    });

    test('filters by an email with no key, and Back from an issue, reload and a shared URL keep it', async ({
        page,
        context,
    }) => {
        await openIssues(page);
        await searchBox(page).focus();
        await expect(
            page.getByRole('list', { name: 'Search examples' }),
        ).toBeVisible();
        await checkEveryViewport(page, 'issues-search-examples');
        await page.setViewportSize({ width: 1280, height: 800 });

        await searchBox(page).pressSequentially('ana@example.com');
        await searchBox(page).press('Enter');

        const chip = page.getByRole('button', {
            name: 'Remove the filter user: ana@example.com',
        });
        await expect(chip).toBeVisible();
        await expect(page).toHaveURL(/\/issues\?user=ana(%40|@)example\.com$/);
        const shared = page.url();

        await page
            .getByRole('button', {
                name: 'Search the titles for ana@example.com instead',
            })
            .click();
        await expect(page).toHaveURL(/\/issues\?query=ana(%40|@)example\.com$/);
        await expect(chip).toHaveCount(0);

        // A change of a filter replaces the history entry, so Back goes from an
        // issue to the list with its filters.
        await openIssues(page, new URL(shared).search);
        await page.getByRole('table').getByRole('link').first().click();
        await expect(page).toHaveURL(/\/issues\/\d+/);
        await page.goBack();
        await expect(chip).toBeVisible();
        await expect(searchBox(page)).toHaveValue('');
        await page.reload();
        await expect(chip).toBeVisible();

        const other = await context.newPage();
        await other.goto(shared);
        await expect(
            other.getByRole('button', {
                name: 'Remove the filter user: ana@example.com',
            }),
        ).toBeVisible();
        await other.close();
    });

    test('keeps the filters when "To" is before "From", and removes one filter of an empty list', async ({
        page,
    }) => {
        await openIssues(
            page,
            '?level=debug&environment=staging&query=no-such-title',
        );

        await expect(
            page.getByText('No issue matches all these filters.'),
        ).toBeVisible();
        await checkEveryViewport(page, 'issues-filters-empty');
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.getByRole('button', { name: 'Remove level: debug' }).click();
        await expect(page).toHaveURL(
            /\/issues\?environment=staging&query=no-such-title$/,
        );

        await page
            .getByLabel('Last seen', { exact: true })
            .selectOption('custom');
        const from = page.getByLabel('From', { exact: true });
        await from.fill('2027-01-10T12:00');
        await from.press('Enter');
        await expect(page).toHaveURL(/from=2027-01-10/);
        await expect(from).toBeFocused();
        const before = page.url();

        const to = page.getByLabel('To', { exact: true });
        await to.fill('2027-01-09T12:00');
        await to.press('Enter');
        await expect(page.getByText('To must be after From')).toBeVisible();
        await expect(to).toBeFocused();
        expect(page.url()).toBe(before);
        await expect(
            page.getByRole('list', { name: 'Active filters' }),
        ).toContainText('2027-01-10 12:00');

        await page.getByRole('button', { name: 'Clear the filters' }).click();
        await expect(page).toHaveURL(/\/issues$/);
        await expect(from).toHaveCount(0);
    });

    test('shows the path that the URL search uses, and one wrong filter keeps the others', async ({
        page,
    }) => {
        await openIssues(
            page,
            `?url=${encodeURIComponent('https://shop.test/orders/5/refund')}&status=closed`,
        );

        await expect(
            page.getByText(
                'The status filter is not valid. The list uses the other filters.',
            ),
        ).toBeVisible();
        await expect(
            page.getByRole('list', { name: 'Active filters' }),
        ).toContainText('/orders/{id}/refund');
    });

    test('shows a toast that names a filter that is not valid', async ({
        page,
    }) => {
        // QA-ux-1, option (b): the server redirects and flashes a warning.
        await page.goto(`${issuesPath()}?status=closed`);

        await expect(page).toHaveURL(/\/issues$/);
        await expect(
            page.getByText(
                'The status filter is not valid. The list uses the other filters.',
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
        await expect(
            page.getByLabel('Environment', { exact: true }),
        ).toBeDisabled();
        await expect(page.getByLabel('Level', { exact: true })).toBeEnabled();
        await expectNoAxeViolations(page);

        rescue = false;
        await message.getByRole('button', { name: 'Try again' }).click();

        await expect(message).toHaveCount(0);
        await expect(
            page.getByLabel('Environment', { exact: true }),
        ).toBeEnabled();
        await expect(
            page
                .getByLabel('Environment', { exact: true })
                .getByRole('option', {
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

            await expect(page.getByLabel('Level', { exact: true })).toHaveCount(
                0,
            );
            await page
                .getByRole('button', { name: 'Filters and sort' })
                .click();

            const sheet = page.getByRole('dialog', {
                name: 'Filters and sort',
            });
            await expect(sheet).toBeVisible();
            await sheet
                .getByLabel('Level', { exact: true })
                .selectOption('error');
            await expect(page).toHaveURL(/\/issues\?level=error$/);
            await sheet.getByLabel('Sort by').selectOption('events');
            await expect(page).toHaveURL(/\/issues\?.*sort=events/);
            await expectNoAxeViolations(page);

            await sheet
                .getByRole('button', { name: 'Show the issues' })
                .click();
            await expect(sheet).toHaveCount(0);
            await expect(
                page.getByRole('button', {
                    name: 'Filters and sort 1 active',
                }),
            ).toBeVisible();

            // The chip remove button is a 40 px touch target.
            const remove = page.getByRole('button', {
                name: 'Remove the filter level: error',
            });
            const box = await remove.boundingBox();
            expect(box!.height).toBeGreaterThanOrEqual(40);
            expect(box!.width).toBeGreaterThanOrEqual(40);

            expect(
                await page.evaluate(() => document.documentElement.scrollWidth),
            ).toBe(360);
        } finally {
            await context.close();
        }
    });
    test('keeps the search when the level changes during the search reload', async ({
        page,
    }) => {
        await openIssues(page);
        const release = await holdRowsReload(page, (url) =>
            url.includes('query='),
        );

        const sent = page.waitForRequest((request) =>
            request.url().includes('query=Redis'),
        );
        await searchBox(page).fill('Redis');
        await sent;
        await page.getByLabel('Level', { exact: true }).selectOption('fatal');
        release();

        await expect(page).toHaveURL(/\/issues\?level=fatal&query=Redis$/);
        await expect(searchBox(page)).toHaveValue('Redis');
        await expect(page.getByLabel('Level', { exact: true })).toHaveValue(
            'fatal',
        );
        await expect(
            page.getByRole('link', { name: /^read error on connection/ }),
        ).toBeVisible();
    });

    test('keeps the level when the search is sent during the level reload', async ({
        page,
    }) => {
        await openIssues(page);
        const release = await holdRowsReload(
            page,
            (url) => url.includes('level=') && !url.includes('query='),
        );

        const sent = page.waitForRequest((request) =>
            request.url().includes('level=fatal'),
        );
        await page.getByLabel('Level', { exact: true }).selectOption('fatal');
        await sent;
        const search = page.waitForRequest((request) =>
            request.url().includes('query=Redis'),
        );
        await searchBox(page).fill('Redis');
        expect((await search).url()).toContain('level=fatal');
        release();

        await expect(page).toHaveURL(/\/issues\?level=fatal&query=Redis$/);
        await expect(searchBox(page)).toHaveValue('Redis');
        await expect(page.getByLabel('Level', { exact: true })).toHaveValue(
            'fatal',
        );
    });

    test('drops the focus move of a chip removal that does not load', async ({
        page,
    }) => {
        await openIssues(page, '?level=fatal');
        await page.route('**/issues*', async (route) => {
            const request = route.request();

            if (
                request.headers()['x-inertia-partial-data'] === 'issues' &&
                !request.url().includes('level=')
            ) {
                await route.abort();

                return;
            }

            await route.continue();
        });

        await page
            .getByRole('button', { name: 'Remove the filter level: fatal' })
            .click();
        await expect(page.getByText('The issues did not load.')).toBeVisible();
        await page.unroute('**/issues*');

        const environment = page.getByLabel('Environment', { exact: true });
        // The choices are a deferred prop. A disabled select takes no focus.
        await expect(environment).toBeEnabled();
        await environment.focus();
        await environment.selectOption('staging');

        await expect(page).toHaveURL(/environment=staging/);
        await expect(
            page.getByRole('button', {
                name: 'Remove the filter environment: staging',
            }),
        ).toBeVisible();
        await expect(environment).toBeFocused();
    });

    test('keeps an old active release as a choice', async ({ page }) => {
        await openIssues(page, '?release=0.0.1-old');

        const button = page.getByRole('button', {
            name: 'Release 0.0.1-old',
        });
        await expect(button).toBeEnabled();
        await button.click();

        await expect(
            page.getByRole('option', { name: '0.0.1-old' }),
        ).toBeVisible();
        await expect(
            page.getByRole('option', { name: '2026.12.1' }),
        ).toBeVisible();
    });
});
