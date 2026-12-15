import { expect, test, type Page } from '@playwright/test';

import { checkEveryViewport, fixtures, logInOnce } from './fixtures';

function storefront(): number {
    const project = fixtures().projects.find(
        ({ name }) => name === 'Storefront',
    );

    if (!project) {
        throw new Error('The e2e seed has no Storefront project.');
    }

    return project.id;
}

/** The seeded issue: 1 in-app frame, then 12 system frames. */
async function openSystemFrames(page: Page): Promise<void> {
    await logInOnce(page, fixtures().users.owner);
    await page.goto(
        `/projects/${storefront()}/issues/${fixtures().issues.systemFrames}`,
    );
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
}

/** A demo issue whose trace has source lines and a handled mechanism. */
async function openInvoiceIssue(page: Page): Promise<void> {
    await logInOnce(page, fixtures().users.owner);
    await page.goto(
        `/projects/${storefront()}/issues?query=${encodeURIComponent('Invoice 1042')}`,
    );
    await page
        .getByRole('link', { name: /Invoice 1042 has no customer email/ })
        .first()
        .click();
    await expect(page.getByRole('heading', { level: 1 })).toContainText(
        'Invoice 1042',
    );
}

function trace(page: Page) {
    return page.getByRole('main').getByRole('region', { name: 'Stack trace' });
}

test.describe('stack trace', () => {
    test('collapses the system frames and copies the trace', async ({
        page,
        context,
    }) => {
        await context.grantPermissions(['clipboard-read', 'clipboard-write']);
        await openSystemFrames(page);

        const section = trace(page);
        await expect(section.getByText('store', { exact: true })).toBeVisible();
        const group = section.getByRole('button', {
            name: 'Show 12 system frames',
        });
        await expect(group).toHaveAttribute('aria-expanded', 'false');
        await expect(section.getByText('handle1', { exact: true })).toHaveCount(
            0,
        );

        await checkEveryViewport(page, 'issue-trace');

        await group.click();
        const hide = section.getByRole('button', {
            name: 'Hide 12 system frames',
        });
        await expect(hide).toHaveAttribute('aria-expanded', 'true');
        await expect(
            section.getByText('handle12', { exact: true }),
        ).toBeVisible();
        await hide.click();

        const frames = section.getByRole('group', { name: 'Frames' });
        await frames.getByRole('button', { name: 'All frames' }).click();
        await expect(
            frames.getByRole('button', { name: 'All frames' }),
        ).toHaveAttribute('aria-pressed', 'true');
        await expect(
            section.getByText('handle1', { exact: true }),
        ).toBeVisible();

        await section.getByRole('button', { name: 'Copy the trace' }).click();
        const text = await page.evaluate(() => navigator.clipboard.readText());
        expect(text.split('\n')).toEqual([
            'RuntimeException: trace with 12 system frames',
            '    at store (app/Http/Controllers/CheckoutController.php:42)',
            ...Array.from(
                { length: 12 },
                (_, n) =>
                    `    at handle${12 - n} (vendor/example/framework/src/Layer${12 - n}.php:${22 - n})`,
            ),
        ]);
    });

    test('explains Handled and lets the keyboard scroll the source', async ({
        page,
    }) => {
        await openInvoiceIssue(page);

        const section = trace(page);
        await expect(
            section.getByText('Handled', { exact: true }),
        ).toBeVisible();
        await expect(
            section.getByText('The app caught this error and reported it.'),
        ).toBeVisible();

        // The newest app frame is open. Its source box is a tab stop.
        const source = section.getByRole('figure', { name: /^Source of / });
        await expect(source).toHaveAttribute('tabindex', '0');
        await source.focus();
        await expect(source).toBeFocused();
        await expect(source).toContainText('Error line:');

        await expect(
            page
                .getByRole('main')
                .getByRole('region', { name: 'Event details' }),
        ).toContainText('Received at');

        // QA-a11y-5: axe finds no scroll area that a keyboard cannot reach.
        await checkEveryViewport(page, 'issue-trace-source');
    });
});

test.describe('stack trace on a phone', () => {
    test.use({
        viewport: { width: 360, height: 740 },
        isMobile: true,
        hasTouch: true,
    });

    test('has 44 px frame controls', async ({ page }) => {
        await openSystemFrames(page);

        const section = trace(page);
        const frames = section.getByRole('group', { name: 'Frames' });

        // QA-mobile-2: "App frames", "All frames" and the group toggle.
        for (const control of [
            frames.getByRole('button', { name: 'App frames' }),
            frames.getByRole('button', { name: 'All frames' }),
            section.getByRole('button', { name: 'Show 12 system frames' }),
            section.getByRole('button', { name: 'Copy the trace' }),
        ]) {
            const box = await control.boundingBox();
            expect(box?.height).toBeGreaterThanOrEqual(44);
        }

        expect(
            await page.evaluate(() => document.documentElement.scrollWidth),
        ).toBe(360);
    });
});
