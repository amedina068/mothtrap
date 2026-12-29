import { expect, test, type Page } from '@playwright/test';

import { fixtures, logInOnce } from './fixtures';

/** Opens a demo issue whose newest app frame has source lines. */
async function openDeclinedCard(page: Page): Promise<void> {
    const project = fixtures().projects.find(
        ({ name }) => name === 'Storefront',
    );

    if (!project) {
        throw new Error('The e2e seed has no Storefront project.');
    }

    await logInOnce(page, fixtures().users.owner);
    await page.goto(
        `/projects/${project.id}/issues?query=${encodeURIComponent('declined card')}`,
    );
    await page.getByRole('link', { name: /^The bank declined card/ }).click();
    await expect(page.getByRole('heading', { level: 1 })).toHaveText(
        /^The bank declined card/,
    );
}

function trace(page: Page) {
    return page.getByRole('main').getByRole('region', { name: 'Stack trace' });
}

test.describe('first screen of an issue', () => {
    test('shows the error line at 1280 x 800 with no scroll', async ({
        page,
    }) => {
        await page.setViewportSize({ width: 1280, height: 800 });
        await openDeclinedCard(page);

        const main = page.getByRole('main');
        await expect(
            main.getByText('PaymentDeclined · CheckoutController::pay'),
        ).toBeInViewport({ ratio: 1 });
        await expect(
            main.getByRole('list', { name: 'Facts of the event' }),
        ).toBeInViewport({ ratio: 1 });
        await expect(
            trace(page).getByText('Error line:').locator('..'),
        ).toBeInViewport();
        // The numbers are next to the trace.
        await expect(main.locator('dt:text-is("Last seen")')).toBeInViewport();
        expect(await page.evaluate(() => window.scrollY)).toBe(0);
    });

    test('opens the ticket menu with the keyboard and gives the focus back', async ({
        page,
    }) => {
        await openDeclinedCard(page);

        const ticket = page.getByRole('button', { name: 'Ticket' });
        await ticket.focus();
        await page.keyboard.press('Enter');
        // The connected trackers load after the page.
        const create = page.getByRole('menuitem', {
            name: /^Create a GitHub issue/,
        });
        await expect(create).toBeVisible();
        await page.keyboard.press('Home');
        await expect(create).toBeFocused();
        await page.keyboard.press('End');
        await page.keyboard.press('Enter');

        const dialog = page.getByRole('dialog');
        await expect(dialog).toBeVisible();
        await page.keyboard.press('Escape');
        await expect(dialog).toHaveCount(0);
        await expect(ticket).toBeFocused();
    });

    test('keeps the ticket URL and shows the error when the server refuses it', async ({
        page,
    }) => {
        await openDeclinedCard(page);
        await page.getByRole('radio', { name: '14 days' }).click();

        const ticket = page.getByRole('button', { name: 'Ticket' });
        await ticket.click();
        await page.getByRole('menuitem', { name: /^Link a ticket/ }).click();

        const dialog = page.getByRole('dialog');
        const url = dialog.getByLabel('Ticket URL');
        const submit = dialog.getByRole('button', { name: 'Link the ticket' });
        const refused = 'https://example.com/not-a-ticket/1';
        await url.fill(refused);
        // The server loads the page again, and then its deferred props.
        const reloaded = page.waitForResponse((response) =>
            (
                response.request().headers()['x-inertia-partial-data'] ?? ''
            ).includes('ticketProviders'),
        );
        await submit.click();
        await reloaded;

        await expect(url).toHaveAttribute('aria-invalid', 'true');
        await expect(url).toHaveAccessibleDescription(
            /Paste the URL of a ticket/,
        );
        await expect(url).toHaveValue(refused);

        await url.fill('https://github.com/acme/shop/issues/4711');
        await url.press('Enter');
        await expect(dialog).toHaveCount(0);
        await expect(ticket).toBeFocused();
        await expect(
            page.getByRole('radio', { name: '14 days' }),
        ).toBeChecked();

        await page
            .getByRole('button', { name: 'Unlink acme/shop#4711' })
            .click();
        await expect(
            page.getByRole('link', { name: 'acme/shop#4711' }),
        ).toHaveCount(0);
    });
});

test.describe('first screen of an issue on a phone', () => {
    test.use({
        viewport: { width: 390, height: 844 },
        isMobile: true,
        hasTouch: true,
    });

    test('shows the message and the error line with no scroll', async ({
        page,
    }) => {
        await openDeclinedCard(page);

        await expect(page.getByRole('heading', { level: 1 })).toBeInViewport({
            ratio: 1,
        });
        await expect(
            trace(page).getByRole('button', { name: /CheckoutController/ }),
        ).toBeInViewport({ ratio: 1 });
        await expect(
            trace(page).getByText('Error line:').locator('..'),
        ).toBeInViewport({ ratio: 1 });
        expect(await page.evaluate(() => window.scrollY)).toBe(0);
    });

    test('shows the function of each issue in the list', async ({ page }) => {
        await page.setViewportSize({ width: 360, height: 740 });
        await openDeclinedCard(page);
        await page.goto(
            new URL(page.url()).pathname.replace(/\/\d+$/, '?status=all'),
        );
        await expect(page.getByRole('table')).toBeVisible();

        // Line 2 has at most two rows, and no text after them.
        const cut = await page
            .locator('[data-slot="issue-origin"]')
            .evaluateAll((lines) =>
                lines
                    .filter((line) => line.scrollHeight > line.clientHeight + 1)
                    .map((line) => line.textContent),
            );
        expect(cut).toEqual([]);
        await expect(
            page
                .getByText(/^Payment.* · CheckoutController::pay$/)
                .filter({ visible: true }),
        ).toHaveCount(1);
    });
});
