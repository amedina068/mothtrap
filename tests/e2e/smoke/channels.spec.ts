import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from '../fixtures';

const NEW_CHANNEL = 'E2E email example';

/** Waits for the page h1 before any other step (B-025). */
async function openChannels(page: Page): Promise<void> {
    await page.goto('/channels');
    await expect(
        page.getByRole('heading', { level: 1, name: 'Channels' }),
    ).toBeVisible();
}

function channelItem(page: Page, name: string) {
    return page
        .getByRole('main')
        .getByRole('listitem')
        .filter({ has: page.getByRole('heading', { level: 2, name }) });
}

/** Deletes the channel through the page, if it is on the page. */
async function deleteIfPresent(page: Page, name: string): Promise<void> {
    await openChannels(page);
    const item = channelItem(page, name);

    if ((await item.count()) === 0) {
        return;
    }

    await item.getByRole('button', { name: `Delete ${name}` }).click();
    await page.getByRole('button', { name: 'Delete the channel' }).click();
    await expect(item).toHaveCount(0);
}

test.describe('notification channels page', () => {
    // The channels that a test adds. afterEach deletes them, also after a
    // timeout of the test (B-037).
    const created = new Set<string>();

    test.afterEach(async ({ page }) => {
        await page.unrouteAll({ behavior: 'wait' });

        for (const name of created) {
            await deleteIfPresent(page, name);
        }

        created.clear();
    });

    test('lists the channels with no stored secret in the page', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.owner);
        await openChannels(page);

        await expect(page.getByRole('main').getByRole('listitem')).toHaveCount(
            3,
        );
        const slack = channelItem(page, '#errors on Slack');
        await expect(slack.getByText('Slack', { exact: true })).toBeVisible();
        await expect(
            slack.getByText('https://hooks.slack.com/…'),
        ).toBeVisible();
        await expect(
            channelItem(page, 'On-call email').getByText('oncall@example.com'),
        ).toBeVisible();

        // The token of the Slack URL and the signing secret are not in the
        // HTML, and not in the page props.
        const html = await page.content();
        expect(html).not.toContain('B0000/example');
        expect(html).not.toContain('whsec_');

        await checkEveryViewport(page, 'channels-index');
    });

    test('the edit form shows a stored secret as set, never its value', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await openChannels(page);

        await channelItem(page, 'Incident bot')
            .getByRole('button', { name: 'Edit Incident bot' })
            .click();
        const dialog = page.getByRole('dialog', { name: 'Edit Incident bot' });

        const url = dialog.getByLabel('Webhook URL');
        await expect(url).toHaveValue('');
        await expect(url).not.toHaveAttribute('required');
        await expect(url).toHaveAccessibleDescription(/A value is set/);
        await expect(
            dialog.getByText('Signing secret', { exact: true }),
        ).toBeVisible();
        // The URL and the signing secret both show the "Set" state.
        await expect(dialog.getByText('Set', { exact: true })).toHaveCount(2);
        await expect(
            dialog.getByRole('checkbox', { name: 'Make a new signing secret' }),
        ).not.toBeChecked();
        expect(await page.content()).not.toContain('whsec_');
        await expectNoAxeViolations(page);

        await dialog.getByRole('button', { name: 'Cancel' }).click();
        await expect(dialog).toHaveCount(0);
    });

    test('the form explains the setup of Teams and of Google Chat', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await openChannels(page);

        await page.getByRole('button', { name: 'Add a channel' }).click();
        const dialog = page.getByRole('dialog', { name: 'Add a channel' });
        await dialog.getByLabel('Type').selectOption('google_chat');
        await expect(dialog.getByText(/then Add webhooks/)).toBeVisible();

        // The server refuses a connector that Microsoft retired, and says how
        // to make a workflow.
        await dialog.getByLabel('Type').selectOption('teams');
        await expect(
            dialog.getByText(/^In Teams, open the menu/),
        ).toBeVisible();
        await dialog.getByLabel('Name').fill('Teams example');
        const url = dialog.getByLabel('Webhook URL');
        await url.fill('https://contoso.webhook.office.com/webhookb2/a/b');
        await dialog.getByRole('button', { name: 'Add the channel' }).click();
        await expect(url).toHaveAttribute('aria-invalid', 'true');
        await expect(url).toHaveAccessibleDescription(
            /Microsoft retired this type of webhook.*click Workflows/,
        );
        await expectNoAxeViolations(page);
    });

    test('adds, pauses and deletes a channel', async ({ page }) => {
        test.slow();
        created.add(NEW_CHANNEL);
        await logInOnce(page, fixtures().users.owner);
        await openChannels(page);

        await page.getByRole('button', { name: 'Add a channel' }).click();
        const dialog = page.getByRole('dialog', { name: 'Add a channel' });
        await dialog.getByLabel('Type').selectOption('email');
        await dialog.getByLabel('Name').fill(NEW_CHANNEL);

        // A server error shows on the field, linked to the input.
        const address = dialog.getByLabel('Email address');
        await address.fill('not an address');
        await dialog.getByRole('button', { name: 'Add the channel' }).click();
        await expect(address).toHaveAttribute('aria-invalid', 'true');
        await expect(address).toHaveAccessibleDescription(/valid email/);

        await address.fill('e2e-alerts@example.com');
        await dialog.getByRole('button', { name: 'Add the channel' }).click();
        await expect(dialog).toHaveCount(0);
        const item = channelItem(page, NEW_CHANNEL);
        await expect(item.getByText('e2e-alerts@example.com')).toBeVisible();

        await item.getByRole('button', { name: `Edit ${NEW_CHANNEL}` }).click();
        await page
            .getByRole('checkbox', { name: 'Send alerts to this channel' })
            .uncheck();
        await page.getByRole('button', { name: 'Save the channel' }).click();
        await expect(item.getByText('Paused')).toBeVisible();

        await item
            .getByRole('button', { name: `Delete ${NEW_CHANNEL}` })
            .click();
        const confirm = page.getByRole('alertdialog', {
            name: `Delete ${NEW_CHANNEL}?`,
        });
        await confirm
            .getByRole('button', { name: 'Delete the channel' })
            .click();
        await expect(item).toHaveCount(0);
        // T-075a: the delete button left with its row. Focus goes to the h1.
        await expect(
            page.getByRole('heading', {
                level: 1,
                name: 'Channels',
            }),
        ).toBeFocused();
    });

    test('a failed save keeps the form and offers Try again', async ({
        page,
    }) => {
        created.add(NEW_CHANNEL);
        await logInOnce(page, fixtures().users.owner);
        await openChannels(page);

        await page.route('**/channels', (route) =>
            route.request().method() === 'POST'
                ? route.fulfill({ status: 500, body: 'error' })
                : route.continue(),
        );
        await page.getByRole('button', { name: 'Add a channel' }).click();
        const dialog = page.getByRole('dialog', { name: 'Add a channel' });
        await dialog.getByLabel('Type').selectOption('email');
        await dialog.getByLabel('Name').fill(NEW_CHANNEL);
        await dialog.getByLabel('Email address').fill('e2e-alerts@example.com');
        await dialog.getByRole('button', { name: 'Add the channel' }).click();

        await expect(dialog.getByRole('alert')).toContainText(
            'The channel was not saved.',
        );
        await page.unrouteAll({ behavior: 'wait' });
        await dialog.getByRole('button', { name: 'Try again' }).click();
        await expect(dialog).toHaveCount(0);
        await expect(channelItem(page, NEW_CHANNEL)).toHaveCount(1);
    });

    test('a member sees the channels with no actions', async ({ page }) => {
        await logInOnce(page, fixtures().users.member);
        await openChannels(page);

        await expect(page.getByRole('main').getByRole('listitem')).toHaveCount(
            3,
        );
        await expect(page.getByRole('main').getByRole('button')).toHaveCount(0);
    });

    test('with no channel, the empty state offers Add a channel', async ({
        page,
    }) => {
        test.slow();
        await logInOnce(page, fixtures().users.noProjects);
        await openChannels(page);

        await expect(page.getByText('No channels.')).toBeVisible();
        await expect(
            page.getByRole('button', { name: 'Add a channel' }),
        ).toHaveCount(1);
        await checkEveryViewport(page, 'channels-index-empty');
    });
});

test.describe('notification channels on a touch screen', () => {
    test.use({ hasTouch: true, isMobile: true });

    test('the channel buttons are at least 44 px high', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.setViewportSize({ width: 360, height: 740 });
        await openChannels(page);

        // QA-mobile-2: Add a channel and the row buttons, Send a test included.
        const buttons = [
            page.getByRole('button', { name: 'Add a channel' }),
            ...(await channelItem(page, 'Incident bot')
                .getByRole('button')
                .all()),
        ];
        expect(buttons).toHaveLength(4);
        await expect(
            page.getByRole('button', { name: 'Send a test to Incident bot' }),
        ).toBeVisible();

        for (const button of buttons) {
            const box = await button.boundingBox();
            expect(box?.height).toBeGreaterThanOrEqual(44);
        }
    });
});
