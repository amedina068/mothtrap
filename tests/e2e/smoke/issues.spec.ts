import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from '../fixtures';

function storefront() {
    const project = fixtures().projects.find(
        (item) => item.name === 'Storefront',
    );

    if (!project) {
        throw new Error('The e2e seed has no Storefront project.');
    }

    return project;
}

function issuesPath(projectId: number): string {
    return `/projects/${projectId}/issues`;
}

function statusNav(page: Page) {
    return page.getByRole('navigation', { name: 'Issue status' });
}

/**
 * Creates a project with no issue for the owner, gives its id to `use`,
 * then deletes it, also when `use` fails. Later tests see the seed as it
 * was.
 */
async function withEmptyProject(
    page: Page,
    use: (projectId: number) => Promise<void>,
): Promise<void> {
    await page.goto('/projects');
    const xsrf = (await page.context().cookies()).find(
        (cookie) => cookie.name === 'XSRF-TOKEN',
    );
    expect(xsrf).toBeDefined();
    const headers = { 'X-XSRF-TOKEN': decodeURIComponent(xsrf!.value) };
    const name = `Empty e2e ${Date.now()}`;

    const created = await page.request.post('/projects', {
        headers,
        form: { name, platform: 'php' },
        maxRedirects: 0,
    });
    expect(created.status()).toBe(302);
    const projectId = Number(
        /\/projects\/(\d+)\//.exec(created.headers().location)?.[1],
    );
    expect(projectId).toBeGreaterThan(0);

    try {
        await use(projectId);
    } finally {
        const deleted = await page.request.delete(`/projects/${projectId}`, {
            headers,
            form: { confirm_name: name },
            maxRedirects: 0,
        });
        expect(deleted.status()).toBe(302);
        expect((await page.request.get(issuesPath(projectId))).status()).toBe(
            404,
        );
    }
}

/**
 * Fails when the page is wider than the viewport. The message names the
 * elements that reach past the right edge, widest first, so a CI failure
 * says what to correct. An element that a scroll box clips does not count.
 */
async function expectNoSidewaysScroll(page: Page, width: number) {
    const report = await page.evaluate(() => {
        const viewport = document.documentElement.clientWidth;
        // A scroll box clips an element only when the box is on the chain
        // of containing blocks of the element. An absolute element skips
        // each ancestor that is not positioned.
        const clipped = (element: Element) => {
            let position = getComputedStyle(element).position;

            for (
                let parent = element.parentElement;
                parent && parent !== document.body;
                parent = parent.parentElement
            ) {
                const style = getComputedStyle(parent);

                if (position === 'fixed') {
                    return false;
                }

                if (position === 'absolute' && style.position === 'static') {
                    continue;
                }

                if (style.overflowX !== 'visible') {
                    return true;
                }

                position = style.position;
            }

            return false;
        };
        const describe = (element: Element) =>
            `${element.tagName.toLowerCase()}${element.id ? `#${element.id}` : ''}.${[...element.classList].slice(0, 6).join('.')} "${(element.textContent ?? '').trim().slice(0, 40)}"`;

        // A text can spill out of its box, so measure the text nodes too.
        const texts: { element: Element; right: number }[] = [];
        const walker = document.createTreeWalker(
            document.body,
            NodeFilter.SHOW_TEXT,
        );

        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
            const range = document.createRange();
            range.selectNodeContents(node);

            if (node.parentElement) {
                texts.push({
                    element: node.parentElement,
                    right: range.getBoundingClientRect().right,
                });
            }
        }

        const outside = [...document.body.querySelectorAll('*')]
            .map((element) => ({
                element,
                right: element.getBoundingClientRect().right,
            }))
            .concat(texts)
            .filter(
                ({ element, right }) =>
                    right > viewport + 0.5 && !clipped(element),
            )
            .sort((a, b) => b.right - a.right)
            .slice(0, 12)
            .map(
                ({ element, right }) =>
                    `${Math.round(right)} px: ${describe(element)}`,
            );

        return {
            scrollWidth: document.documentElement.scrollWidth,
            outside,
        };
    });

    expect(
        report.scrollWidth,
        `horizontal scroll. Past the right edge: ${report.outside.join(' | ')}`,
    ).toBe(width);
}

/** Opens the list and waits for the h1 and the deferred tab counts. */
async function openIssues(page: Page, search = ''): Promise<void> {
    await page.goto(`${issuesPath(storefront().id)}${search}`);
    await expect(
        page.getByRole('heading', { level: 1, name: 'Issues' }),
    ).toBeVisible();
    await expect(
        statusNav(page).getByRole('link', { name: /^Unresolved \d+ issues$/ }),
    ).toBeVisible();
}

test.describe('issues list', () => {
    test.beforeEach(async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
    });

    test('shows the table with the status tabs, the columns and axe clean', async ({
        page,
    }) => {
        await openIssues(page);

        await expect(page).toHaveTitle(/^Issues - Storefront - Mothtrap$/);
        await expect(page.getByRole('heading', { level: 1 })).toHaveCount(1);

        const tabs = statusNav(page).getByRole('link');
        await expect(tabs).toHaveText([
            /^Unresolved\s*\d+\s*issues$/,
            /^Resolved\s*\d+\s*issues$/,
            /^Muted\s*\d+\s*issues$/,
            'All',
        ]);
        await expect(
            statusNav(page).getByRole('link', { name: /^Unresolved/ }),
        ).toHaveAttribute('aria-current', 'page');

        const table = page.getByRole('table', {
            name: 'Unresolved issues, sorted by last seen',
        });
        await expect(table).toBeVisible();

        for (const name of [
            'Issue',
            '24 hours',
            'Events',
            'Users',
            'Last seen',
            'Assignee',
        ]) {
            await expect(
                table.getByRole('columnheader', { name, exact: true }),
            ).toBeVisible();
        }

        await expect(
            table.getByRole('columnheader', { name: 'Last seen' }),
        ).toHaveAttribute('aria-sort', 'descending');

        const title = 'trace with 12 system frames';
        const row = table.getByRole('row').filter({ hasText: title });
        await expect(row.getByRole('link', { name: title })).toHaveAttribute(
            'href',
            new RegExp(`/issues/${fixtures().issues.systemFrames}$`),
        );
        await expect(row.getByText('Level error')).toBeVisible();
        // QA-ux-6: "Last seen" is a `Time`, a tab stop outside the row link.
        await expect(
            row.locator('time[datetime]').filter({ visible: true }),
        ).toHaveAttribute('tabindex', '0');
        await expect(row.locator('a time')).toHaveCount(0);
        await expect(row.getByText('Nobody')).toBeVisible();

        // QA-a11y-7: the level badges pass color-contrast in both themes.
        await checkEveryViewport(page, 'issues');
    });

    test('switches to the Muted tab and keeps the URL in step', async ({
        page,
    }) => {
        await openIssues(page);

        await statusNav(page)
            .getByRole('link', { name: /^Muted/ })
            .click();

        await expect(page).toHaveURL(/\/issues\?status=muted$/);
        await expect(
            statusNav(page).getByRole('link', { name: /^Muted/ }),
        ).toHaveAttribute('aria-current', 'page');
        const table = page.getByRole('table', {
            name: 'Muted issues, sorted by last seen',
        });
        await expect(
            table.getByRole('link', {
                name: 'Low disk space on worker-2: 512 MB free',
            }),
        ).toBeVisible();
        await expect(
            table.getByRole('link', {
                name: 'trace with 12 system frames',
            }),
        ).toHaveCount(0);
    });

    test('opens the issue with a click on the row, and keeps the text and a new tab', async ({
        page,
        context,
    }) => {
        await openIssues(page);
        const list = page.url();
        const row = page.getByRole('table').getByRole('row').nth(1);
        const href = await row.getByRole('link').getAttribute('href');
        const place = row.getByText('Nobody');

        // The checkbox cell selects the issue. It does not open the issue.
        await row.getByRole('checkbox').click();
        await expect(row.getByRole('checkbox')).toBeChecked();
        await row.getByRole('checkbox').click();
        expect(page.url()).toBe(list);

        // A drag over the title selects its text.
        const title = await row.getByRole('link').boundingBox();
        const line = await row
            .getByText(/^MOTH-\d+$/)
            .first()
            .boundingBox();
        await page.mouse.move(line!.x + 1, line!.y + line!.height / 2);
        await page.mouse.down();
        await page.mouse.move(
            title!.x + title!.width + 4,
            line!.y + line!.height / 2,
            { steps: 5 },
        );
        await page.mouse.up();
        expect(
            await page.evaluate(() => window.getSelection()?.toString()),
        ).not.toBe('');
        expect(page.url()).toBe(list);
        await page.evaluate(() => window.getSelection()?.removeAllRanges());

        const opened = context.waitForEvent('page');
        await place.click({ button: 'middle' });
        const tab = await opened;
        await expect(tab).toHaveURL(new RegExp(`${href}$`));
        await tab.close();
        expect(page.url()).toBe(list);

        await place.click();
        await expect(page).toHaveURL(new RegExp(`${href}$`));
    });

    test('opens a new page with Shift and with Control on the row, after a click somewhere else', async ({
        page,
        context,
    }) => {
        await openIssues(page);
        const list = page.url();
        const row = page.getByRole('table').getByRole('row').nth(2);
        const href = await row.getByRole('link').getAttribute('href');

        for (const key of ['Shift', 'Control'] as const) {
            // The click is the start of a selection that Shift extends.
            await page.getByRole('heading', { level: 1 }).click();
            const opened = context.waitForEvent('page', { timeout: 5_000 });
            await row.getByText('Nobody').click({ modifiers: [key] });
            const next = await opened;
            await expect(next).toHaveURL(new RegExp(`${href}$`));
            await next.close();
            expect(
                await page.evaluate(() => window.getSelection()?.toString()),
            ).toBe('');
            expect(page.url()).toBe(list);
        }
    });

    test('shows the full name of a long release of a regression at 1440 and 390 px', async ({
        page,
    }) => {
        const release =
            'storefront-checkout-service@2026.12.1-rc.4+build.20261228';
        await page.route('**/issues?status=all', async (route) => {
            const response = await route.fetch();
            const body = await response.json();
            // The deferred props have no rows.
            Object.assign(body.props.issues?.data[0] ?? {}, {
                status: 'unresolved',
                is_regression: true,
                regressed_at: '2026-12-10T08:00:00Z',
                regressed_in_release: release,
            });
            await route.fulfill({ response, json: body });
        });
        await openIssues(page);
        await statusNav(page).getByRole('link', { name: 'All' }).click();
        const name = page.getByRole('table').getByText(release);

        for (const width of [1440, 390]) {
            await page.setViewportSize({ width, height: 844 });
            await expect(name).toBeVisible();
            // No part of the name is cut.
            expect(
                await name.evaluate((node) => {
                    const box = node.getBoundingClientRect();
                    const cell = node.closest('td')!.getBoundingClientRect();

                    return (
                        node.scrollWidth <= node.clientWidth + 1 &&
                        box.right <= cell.right
                    );
                }),
                `${width} px`,
            ).toBe(true);
            await expectNoSidewaysScroll(page, width);
        }
    });

    test('sorts by events with the sort select', async ({ page }) => {
        await openIssues(page);

        await page.getByLabel('Sort by').selectOption('events');

        await expect(page).toHaveURL(/\/issues\?sort=events$/);
        const table = page.getByRole('table', {
            name: 'Unresolved issues, sorted by events',
        });
        await expect(
            table.getByRole('columnheader', { name: 'Events' }),
        ).toHaveAttribute('aria-sort', 'descending');
        await expect(
            table.getByRole('columnheader', { name: 'Last seen' }),
        ).not.toHaveAttribute('aria-sort');
        // The demo issue with the most events comes first.
        await expect(table.getByRole('row').nth(1)).toContainText(
            'NotFoundHttpException',
        );
    });

    test('shows the skeleton counts while the deferred props load', async ({
        page,
    }) => {
        let release: () => void = () => {};
        const held = new Promise<void>((resolve) => (release = resolve));

        await page.route('**/issues*', async (route) => {
            const partial = route.request().headers()['x-inertia-partial-data'];

            if (partial?.includes('statusCounts')) {
                await held;
            }

            await route.continue();
        });

        await page.goto(issuesPath(storefront().id));
        await expect(
            page.getByRole('heading', { level: 1, name: 'Issues' }),
        ).toBeVisible();
        await expect(
            statusNav(page).getByRole('link', { name: 'Unresolved' }),
        ).toBeVisible();
        await expect(
            statusNav(page).locator('[data-slot=skeleton]'),
        ).toHaveCount(3);

        release();
        await expect(
            statusNav(page).getByRole('link', {
                name: /^Unresolved \d+ issues$/,
            }),
        ).toBeVisible();
        await expect(
            statusNav(page).locator('[data-slot=skeleton]'),
        ).toHaveCount(0);
    });

    test('shows a retry, not an endless skeleton, when the counts do not load', async ({
        page,
    }) => {
        // The server rescues a deferred prop that fails (IssueListPropsTest).
        // Here the browser gets that rescued response until the retry.
        let rescue = true;

        await page.route('**/issues*', async (route) => {
            const partial = route.request().headers()['x-inertia-partial-data'];

            if (!rescue || !partial?.includes('statusCounts')) {
                await route.continue();

                return;
            }

            const response = await route.fetch();
            const body = await response.json();
            delete body.props.statusCounts;
            body.rescuedProps = ['statusCounts'];
            await route.fulfill({ response, json: body });
        });

        await page.goto(issuesPath(storefront().id));
        await expect(
            page.getByRole('heading', { level: 1, name: 'Issues' }),
        ).toBeVisible();

        const message = page.getByRole('status').filter({
            hasText: 'The counts did not load.',
        });
        await expect(message).toBeVisible();
        await expect(
            statusNav(page).locator('[data-slot=skeleton]'),
        ).toHaveCount(0);
        await expectNoAxeViolations(page);

        rescue = false;
        await message.getByRole('button', { name: 'Try again' }).click();

        await expect(
            statusNav(page).getByRole('link', {
                name: /^Unresolved \d+ issues$/,
            }),
        ).toBeVisible();
        await expect(message).toHaveCount(0);
    });

    test('shows an error with Retry when the list does not load', async ({
        page,
    }) => {
        await openIssues(page);

        await page.route('**/issues?status=resolved', (route) =>
            route.fulfill({ status: 500, body: 'Server error' }),
        );
        await statusNav(page)
            .getByRole('link', { name: /^Resolved/ })
            .click();

        const alert = page.getByRole('alert');
        await expect(alert).toContainText('The issues did not load.');
        await expect(page.getByRole('table')).toHaveCount(0);

        await page.unroute('**/issues?status=resolved');
        await alert.getByRole('button', { name: 'Try again' }).click();

        await expect(page).toHaveURL(/\/issues\?status=resolved$/);
        await expect(
            page.getByRole('table', {
                name: 'Resolved issues, sorted by last seen',
            }),
        ).toBeVisible();
        await expect(page.getByRole('alert')).toHaveCount(0);
    });

    test('shows "No issue matches these filters." and clears the filters', async ({
        page,
    }) => {
        await page.goto(
            `${issuesPath(storefront().id)}?query=no-such-issue-example`,
        );

        await expect(
            page.getByText('No issue matches these filters.'),
        ).toBeVisible();
        await page.getByRole('button', { name: 'Clear the filters' }).click();

        await expect(page).toHaveURL(/\/issues$/);
        await expect(page.getByRole('table')).toBeVisible();
    });

    test('shows "No errors yet." with the setup guide on a new project', async ({
        page,
    }) => {
        await withEmptyProject(page, async (projectId) => {
            await page.goto(issuesPath(projectId));

            await expect(page.getByText('No errors yet.')).toBeVisible();
            await expect(
                page.getByRole('link', { name: 'Open the setup guide' }),
            ).toHaveAttribute(
                'href',
                new RegExp(`/projects/${projectId}/first-event$`),
            );
            await expect(page.getByRole('table')).toHaveCount(0);
        });
    });

    test('shows the full title of a long issue in a tooltip', async ({
        page,
    }) => {
        await openIssues(page);
        await page.setViewportSize({ width: 360, height: 740 });

        const title =
            'Illuminate\\Http\\Client\\ConnectionException: cURL error 28: Operation timed out after 10001 milliseconds';
        const link = page.getByRole('link', {
            name: 'cURL error 28: Operation timed out after 10001 milliseconds',
        });

        await expect(link).toHaveAttribute('title', title);
    });

    test('shows the four tabs at 360 px with 44 px touch targets', async ({
        browser,
    }) => {
        const context = await browser.newContext({
            viewport: { width: 360, height: 740 },
            hasTouch: true,
            isMobile: true,
        });
        try {
            const page = await context.newPage();
            await logInOnce(page, fixtures().users.owner);
            await openIssues(page);

            expect(
                await page.evaluate(
                    () => window.matchMedia('(pointer: coarse)').matches,
                ),
            ).toBe(true);

            // QA-mobile-3: each tab is inside the viewport, with no scroll.
            for (const tab of await statusNav(page).getByRole('link').all()) {
                const box = await tab.boundingBox();
                expect(box).not.toBeNull();
                expect(box!.x).toBeGreaterThanOrEqual(0);
                expect(box!.x + box!.width).toBeLessThanOrEqual(360);
                // QA-mobile-2: 44 x 44 on a coarse pointer.
                expect(box!.height).toBeGreaterThanOrEqual(44);
                expect(box!.width).toBeGreaterThanOrEqual(44);
            }

            // UX-5: at 360 px the row shows the title, the level and the last
            // seen time. The other columns move under the title.
            const table = page.getByRole('table');
            await expect(
                table.getByRole('columnheader', { name: 'Events' }),
            ).toBeHidden();
            const row = table.getByRole('row').nth(1);
            await expect(row.getByText(/^Level /)).toBeVisible();
            await expect(
                row.locator('time[datetime]').filter({ visible: true }),
            ).toHaveCount(1);
            await expect(row.getByText(/\d+ events?$/)).toBeVisible();
        } finally {
            await context.close();
        }
    });

    test('keeps the page at 768 and 360 px when the counts are large, and the tab strip scrolls with a cue', async ({
        browser,
    }) => {
        const context = await browser.newContext({
            viewport: { width: 360, height: 740 },
        });

        try {
            const page = await context.newPage();
            await logInOnce(page, fixtures().users.owner);
            await page.route('**/issues*', async (route) => {
                const partial = route.request().headers()[
                    'x-inertia-partial-data'
                ];

                if (!partial?.includes('statusCounts')) {
                    await route.continue();

                    return;
                }

                const response = await route.fetch();
                const body = await response.json();
                body.props.statusCounts = {
                    unresolved: 9999,
                    resolved: 9999,
                    muted: 9999,
                };
                await route.fulfill({ response, json: body });
            });

            await page.goto(issuesPath(storefront().id));
            await expect(
                page.getByRole('heading', { level: 1, name: 'Issues' }),
            ).toBeVisible();
            await expect(
                statusNav(page).getByRole('link', {
                    name: 'Unresolved 9,999 issues',
                }),
            ).toBeVisible();

            // The font widths differ between machines: in CI the Muted count
            // reached past 360 px, and here it did not. Wider tab text puts
            // the last counts past the edge on every machine.
            await page.addStyleTag({
                content:
                    'nav[aria-label="Issue status"] a { letter-spacing: 0.15em; }',
            });

            // QA-mobile-3: the page never scrolls sideways. At 768 px the
            // menu takes a part of the width, so the toolbar has less space.
            for (const width of [768, 360]) {
                await page.setViewportSize({ width, height: 740 });
                await expectNoSidewaysScroll(page, width);
            }

            // The strip scrolls on its own and shows a cue at the end.
            const strip = statusNav(page).getByRole('list');
            const overflows = await strip.evaluate(
                (list) => list.scrollWidth > list.clientWidth,
            );
            expect(overflows).toBe(true);
            const cue = statusNav(page).locator('[data-slot=scroll-cue]');
            await expect(cue).toBeVisible();

            // At the end of the strip, the cue goes away.
            await strip.evaluate((list) => {
                list.scrollLeft = list.scrollWidth;
            });
            await expect(cue).toBeHidden();
            // The last tab can end a fraction of a pixel past the edge
            // (CI measured 0.9955), so a ratio of 1 is too strict.
            await expect(
                statusNav(page).getByRole('link', { name: 'All' }),
            ).toBeInViewport({ ratio: 0.95 });

            await expectNoAxeViolations(page);
        } finally {
            await context.close();
        }
    });
});
