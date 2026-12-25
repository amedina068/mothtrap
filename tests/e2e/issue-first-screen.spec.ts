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
        await expect(
            page.getByRole('menuitem', { name: /^Create a GitHub issue/ }),
        ).toBeFocused();
        await page.keyboard.press('End');
        await page.keyboard.press('Enter');

        const dialog = page.getByRole('dialog');
        await expect(dialog).toBeVisible();
        await page.keyboard.press('Escape');
        await expect(dialog).toHaveCount(0);
        await expect(ticket).toBeFocused();
    });
});

test.describe('first screen of an issue on a phone', () => {
    test.use({
        viewport: { width: 390, height: 844 },
        isMobile: true,
        hasTouch: true,
    });

    test('shows the message and the first app frame with no scroll', async ({
        page,
    }) => {
        await openDeclinedCard(page);

        await expect(page.getByRole('heading', { level: 1 })).toBeInViewport({
            ratio: 1,
        });
        await expect(
            trace(page).getByRole('button', { name: /CheckoutController/ }),
        ).toBeInViewport({ ratio: 1 });
        expect(await page.evaluate(() => window.scrollY)).toBe(0);
    });
});
