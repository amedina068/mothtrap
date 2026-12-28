import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    fixtures,
    logInOnce,
    pageData,
    sendJson,
} from './fixtures';

const LOGGED =
    'Test email logged, not sent. Set MAIL_MAILER to a mailer that sends email.';
const RATE_LIMITED = 'Too many requests. Wait a minute, then try again.';

/** Waits for the page h1 before any other step (B-025). */
async function openChannels(page: Page): Promise<void> {
    await page.goto('/channels');
    await expect(
        page.getByRole('heading', { level: 1, name: 'Channels', exact: true }),
    ).toBeVisible();
}

async function deleteChannels(page: Page, name: string): Promise<void> {
    const { props } = await pageData(page, '/channels');
    const channels = props.channels as { id: number; name: string }[];

    for (const channel of channels.filter((c) => c.name === name)) {
        const response = await sendJson(
            page,
            'DELETE',
            `/channels/${channel.id}`,
            {},
        );
        expect(response.status()).toBe(302);
    }
}

test.describe('send a test notification', () => {
    test('with MAIL_MAILER=log, the banner shows and the toast says logged, not sent', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        await openChannels(page);

        const banner = page
            .getByRole('status')
            .filter({ hasText: 'Email is not set up' });
        await expect(banner).toContainText('Set up email');
        // The banner wraps at 360 px and passes axe in light and dark.
        await checkEveryViewport(page, 'channels-mail-banner');

        await page
            .getByRole('button', { name: 'Send a test to On-call email' })
            .click();
        await expect(page.getByText(LOGGED)).toBeVisible();
    });

    test.describe('PagerDuty', () => {
        const name = 'E2E PagerDuty';

        test.afterEach(async ({ page }) => {
            await deleteChannels(page, name);
        });

        // The test never confirms the send, because the server of the smoke
        // uses the real network.
        test('a person pastes one key, and the test asks first', async ({
            page,
        }) => {
            test.slow();
            await logInOnce(page, fixtures().users.owner);
            await openChannels(page);

            await page
                .getByRole('button', { name: 'Add a channel' })
                .first()
                .click();
            const form = page.getByRole('dialog');
            await form.getByLabel('Type').selectOption('pagerduty');
            await form.getByLabel('Name').fill(name);
            await form
                .getByLabel('Integration key')
                .fill('0123456789abcdef0123456789abcdef');
            await expect(form.getByLabel('Service region')).toHaveValue('us');
            await checkEveryViewport(page, 'channel-form-pagerduty');
            await form.getByRole('button', { name: 'Add the channel' }).click();
            await expect(form).toHaveCount(0);
            await expect(page.getByText('events.pagerduty.com')).toBeVisible();

            await page
                .getByRole('button', { name: `Send a test to ${name}` })
                .click();
            const question = page.getByRole('alertdialog');
            await expect(question).toContainText(
                'PagerDuty can notify the person on call.',
            );
            await question.getByRole('button', { name: 'Cancel' }).click();
            await expect(question).toHaveCount(0);
        });
    });

    test.describe('rate limit', () => {
        // The test sends as the owner of the organization with no project,
        // so the rate limit of the demo owner stays free for other tests.
        const name = 'E2E rate limit email';

        test.afterEach(async ({ page }) => {
            await deleteChannels(page, name);
        });

        test('the eleventh test in one minute shows the 429 toast, not a dialog', async ({
            page,
        }) => {
            test.slow();
            await logInOnce(page, fixtures().users.noProjects);
            const created = await sendJson(page, 'POST', '/channels', {
                type: 'email',
                name,
                address: 'rate-limit@example.com',
            });
            expect(created.status()).toBe(302);
            await openChannels(page);

            const button = page.getByRole('button', {
                name: `Send a test to ${name}`,
            });

            // The route allows 10 tests in one minute. The limit is a token
            // bucket: it gives back one test each 6 seconds, so a slow
            // server needs more than 11 clicks. A retry in the same minute
            // gets the 429 earlier.
            let status = 0;

            for (let n = 1; n <= 30 && status !== 429; n++) {
                const [response] = await Promise.all([
                    page.waitForResponse(
                        (r) =>
                            r.request().method() === 'POST' &&
                            r.url().endsWith('/test'),
                    ),
                    button.click(),
                ]);
                status = response.status();
                await expect(button).not.toHaveAttribute('aria-busy');
            }

            expect(status).toBe(429);
            await expect(page.getByText(RATE_LIMITED)).toBeVisible();
            await expect(page.getByRole('dialog')).toHaveCount(0);
        });
    });
});
