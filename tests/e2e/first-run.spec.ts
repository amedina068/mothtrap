import { execFile, execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { networkInterfaces } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';

import { expect, test, type Page } from '@playwright/test';

import { checkEveryViewport, expectNoAxeViolations } from './fixtures';
import { binary, servers } from './servers';

/**
 * The first-run journey on a new instance (T-079): Setup, create a
 * project, the setup guide, the first event, the default alert rule with
 * the mail note, and an email channel test with MAIL_MAILER=log. Then a new
 * error goes to a webhook with no other step. It runs on the first-run server of tests/e2e/servers.ts, not on the demo data.
 */
const { firstRun } = servers;
const OWNER = {
    name: 'Fern Example',
    email: 'fern@example.com',
    password: 'first-run-password-example',
};

test.use({ baseURL: firstRun.url, trace: 'on' });

function setupUrl(): string {
    const state = path.resolve('tests/e2e/.state/first-run.json');

    return (JSON.parse(readFileSync(state, 'utf8')) as { setup_url: string })
        .setup_url;
}

/** Writes the first event of the project, as the ingest does. */
function sendFirstEvent(projectId: number): void {
    execFileSync(binary, ['e2e:first-run', 'event', `${projectId}`], {
        env: { ...process.env, ...firstRun.env },
    });
}

/**
 * Sends one error through the ingest, as an SDK does. The ingest reads the keys
 * again every 5 seconds, and it answers 403 for a new key before that.
 */
async function sendError(page: Page, key: string, text: string): Promise<void> {
    await expect(async () => {
        const response = await page.request.post('/api/ingest/v1/batch', {
            headers: { Authorization: `Bearer ${key}` },
            data: {
                sdk: { name: 'e2e', version: '1' },
                items: [
                    {
                        type: 'event',
                        data: { level: 'error', message: { formatted: text } },
                    },
                ],
            },
        });
        expect(response.ok(), await response.text()).toBe(true);
    }).toPass({ timeout: 15_000 });
}

/**
 * One pass of the alert loop and of the queue worker. It does not block this
 * process, because the webhook of the test answers from it.
 */
async function sendAlerts(): Promise<void> {
    for (const command of [
        ['alerts:dispatch'],
        ['queue:work', '--stop-when-empty'],
    ]) {
        await promisify(execFile)(binary, command, {
            env: { ...process.env, ...firstRun.env },
        });
    }
}

type Alert = {
    type: string;
    project?: { name: string };
    issue?: { title: string };
};

/**
 * A webhook on an address of this computer that is not the loopback, because
 * the server always refuses the loopback.
 */
async function webhook() {
    const host = Object.values(networkInterfaces())
        .flat()
        .find((address) => address?.family === 'IPv4' && !address.internal);

    if (!host) {
        throw new Error('This computer has no network address for a webhook.');
    }

    const alerts: Alert[] = [];
    const server = createServer((request, response) => {
        let body = '';
        request.on('data', (chunk) => (body += chunk));
        request.on('end', () => {
            alerts.push(JSON.parse(body) as Alert);
            response.end('ok');
        });
    });
    await new Promise<void>((resolve) =>
        server.listen(0, host.address, resolve),
    );
    const { port } = server.address() as { port: number };

    return {
        url: `http://${host.address}:${port}/hook?token=${TOKEN}`,
        alerts,
        close: () => server.close(),
    };
}

const TOKEN = 'first-run-secret-token';

async function heading(page: Page, name: string | RegExp): Promise<void> {
    await expect(page.getByRole('heading', { level: 1, name })).toBeVisible();
}

test('a new instance goes from setup to the first event and an alert channel', async ({
    page,
}) => {
    test.slow();
    await page.addInitScript(() => {
        // The test hook of hooks/use-live-poll.ts: poll every 300 ms.
        (
            window as Window & { __MOTHTRAP_LIVE_POLL_MS__?: number }
        ).__MOTHTRAP_LIVE_POLL_MS__ = 300;
    });

    // 1. Setup. A retry finds the instance set up and logs in.
    await page.goto(setupUrl());

    if (new URL(page.url()).pathname === '/login') {
        await page.getByLabel('Email address').fill(OWNER.email);
        await page.getByLabel('Password', { exact: true }).fill(OWNER.password);
        await page.getByRole('button', { name: 'Log in' }).click();
        await expect(page.getByRole('banner')).toBeVisible();
    } else {
        await heading(page, 'Set up Mothtrap');
        await expectNoAxeViolations(page);
        await page.getByLabel('Name').fill(OWNER.name);
        await page.getByLabel('Email address').fill(OWNER.email);
        await page.getByLabel('Password', { exact: true }).fill(OWNER.password);
        await page.getByRole('button', { name: 'Create your account' }).click();
        await heading(page, /^Send the first event to /);
    }

    // 2. Create a project. It opens the setup guide of the project.
    await page.goto('/projects/create');
    await heading(page, 'New project');
    await expectNoAxeViolations(page);
    const name = `Checkout API ${Date.now()}`;
    await page.getByLabel('Name').fill(name);
    await page.getByText('Node.js', { exact: true }).click();
    await page.getByRole('button', { name: 'Create the project' }).click();

    // 3. The setup guide waits for the first event.
    await heading(page, `Send the first event to ${name}`);
    const projectId = projectOf(page);
    await expectNoAxeViolations(page);
    const menu = page.getByRole('navigation', { name: 'Main' });
    await expect(menu.getByRole('link', { name: 'Setup guide' })).toBeVisible();

    // The server sends no email, so the guide asks for a webhook.
    const target = page.getByLabel('Slack, Discord or other webhook URL');
    await target.fill('oncall@example.com');
    await target.press('Enter');
    await expect(target).toHaveAccessibleDescription(
        /This server does not send email\. Enter a webhook URL\./,
    );
    await expectNoAxeViolations(page);

    // 4. The first event arrives, and the live poll shows it.
    sendFirstEvent(projectId);
    await expect(
        page.getByRole('status').filter({ hasText: 'First event received' }),
    ).toBeVisible();
    await page.getByRole('link', { name: 'Open the issue' }).click();
    await heading(page, /Invoice 1042 has no customer email/);
    // The guide leaves the menu. The keys page has a link to it.
    await expect(menu.getByRole('link', { name: 'Setup guide' })).toHaveCount(
        0,
    );
    await expectNoAxeViolations(page);

    // 5. The default alert rules, with the note that they send to no one.
    await page.goto(`/projects/${projectId}/alerts`);
    await heading(page, 'Alert rules');
    await expect(
        page.getByRole('heading', { level: 2, name: 'New issues' }),
    ).toBeVisible();
    await expect(
        page.getByRole('heading', { level: 2, name: 'Regressions' }),
    ).toBeVisible();
    const nobody = page
        .getByRole('status')
        .filter({ hasText: `No one gets the alerts of ${name}.` });
    await expect(nobody).toBeVisible();
    await expectNoAxeViolations(page);

    // The issue list sends an admin to this page.
    await page.goto(`/projects/${projectId}/issues`);
    await nobody.getByRole('link', { name: 'Add a channel' }).click();
    await heading(page, 'Alert rules');

    // 6. Add an email channel and send a test: logged, not sent.
    await page.goto('/channels');
    const channel = `On-call ${Date.now()}`;
    const dialog = await openChannelForm(page);
    await expect(dialog.getByLabel('Type')).toHaveValue('slack');
    await dialog.getByLabel('Type').selectOption('email');
    await expect(dialog.getByLabel('Type')).toHaveAccessibleDescription(
        /This server does not send email\./,
    );
    await dialog.getByLabel('Name').fill(channel);
    await dialog.getByLabel('Email address').fill('oncall@example.com');
    await dialog.getByRole('button', { name: 'Add the channel' }).click();
    await expect(dialog).toHaveCount(0);

    await page
        .getByRole('button', { name: `Send a test to ${channel}` })
        .click();
    await expect(
        page.getByText('Test email logged, not sent.', { exact: false }),
    ).toBeVisible();
    await expect(
        page
            .getByRole('status')
            .filter({ hasText: 'Email alerts stay on this server.' }),
    ).toBeVisible();
    await expectNoAxeViolations(page);

    // The email goes to the log, so the alerts still reach no one.
    await page.goto(`/projects/${projectId}/issues`);
    await expect(nobody).toBeVisible();
});

/** The project of the setup guide on the page. */
function projectOf(page: Page): number {
    const id = Number(/\/projects\/(\d+)\/first-event$/.exec(page.url())?.[1]);
    expect(id).toBeGreaterThan(0);

    return id;
}

async function openChannelForm(page: Page) {
    await heading(page, 'Notification channels');
    await page.getByRole('button', { name: 'Add a channel' }).first().click();

    return page.getByRole('dialog', { name: 'Add a channel' });
}

/** Creates a project, and gives its id and its server key from the guide. */
async function createProject(page: Page, name: string) {
    await page.goto('/projects/create');
    await page.getByLabel('Name').fill(name);
    await page.getByRole('button', { name: 'Create the project' }).click();
    await heading(page, `Send the first event to ${name}`);
    await page.getByRole('tab', { name: 'Other' }).click();
    const key = /mts_[A-Za-z0-9]{8,}/.exec(await page.content())?.[0] ?? '';
    expect(key).not.toBe('');

    return { id: projectOf(page), key };
}

/** Removes each channel of the rule "New issues" in the rule editor. */
async function removeChannels(page: Page, projectId: number): Promise<void> {
    await page.goto(`/projects/${projectId}/alerts`);
    await page
        .getByRole('button', { name: 'Edit the rule New issues' })
        .click();
    const editor = page.getByRole('dialog', { name: 'Edit New issues' });
    const checked = editor
        .getByRole('group', { name: 'Channels' })
        .getByRole('checkbox', { checked: true });

    while ((await checked.count()) > 0) {
        await checked.first().click();
    }

    await editor.getByRole('button', { name: 'Save the rule' }).click();
    await expect(editor).toHaveCount(0);
}

/** The instance of the first test has an email channel, which sends nothing. */
test('a webhook gets the new errors with no other step', async ({ page }) => {
    test.slow();
    const hook = await webhook();
    // A name with no space must not make a page wider than a phone.
    const long = 'a-very-long-name-with-no-space-in-it-at-all-'.repeat(2);
    const stamp = Date.now();

    try {
        await page.goto('/login');
        await page.getByLabel('Email address').fill(OWNER.email);
        await page.getByLabel('Password', { exact: true }).fill(OWNER.password);
        await page.getByRole('button', { name: 'Log in' }).click();
        await expect(page.getByRole('banner')).toBeVisible();

        // 1. The rules have only the email channel. The webhook joins them.
        const shop = await createProject(page, `Shop ${stamp}`);
        await page.goto('/channels');
        const dialog = await openChannelForm(page);
        await dialog.getByLabel('Type').selectOption('webhook');
        await dialog.getByLabel('Name').fill(`Bot-${long}`);
        await dialog.getByLabel('Webhook URL').fill(hook.url);
        await dialog.getByRole('button', { name: 'Add the channel' }).click();
        await expect(
            page.getByText(
                'Channel added. It gets the alerts of all projects.',
            ),
        ).toBeVisible();
        await expect(dialog).toHaveCount(0);
        expect(await page.content()).not.toContain(TOKEN);
        await page.getByRole('button', { name: 'Done' }).click();
        await checkEveryViewport(page, 'channels-long-name');

        await sendError(page, shop.key, 'Payment 17 failed');
        await expect(async () => {
            await sendAlerts();
            expect(hook.alerts).toHaveLength(1);
        }).toPass();
        expect(hook.alerts[0]).toMatchObject({
            type: 'issue.new',
            project: { name: `Shop ${stamp}` },
        });

        // 2. A project whose rule for new issues has no channel.
        const name = `${long}${stamp}`;
        const second = await createProject(page, name);
        await removeChannels(page, second.id);
        const nobody = page.getByRole('status').filter({
            hasText: `No one gets the alerts of the rule New issues in ${name}.`,
        });
        await expect(nobody).toBeVisible();
        await checkEveryViewport(page, 'alerts-choose-channel');
        await page.goto(`/projects/${second.id}/first-event`);
        await expect(nobody).toBeVisible();
        await checkEveryViewport(page, 'first-event-choose-channel');
        await page.goto(`/projects/${second.id}/issues`);
        await expect(nobody).toBeVisible();
        await checkEveryViewport(page, 'issues-nobody');
        await nobody.getByRole('link', { name: 'Choose a channel' }).click();

        // 3. One click, with the keyboard, and the next error goes out.
        await heading(page, 'Alert rules');
        await page.getByRole('button', { name: `Use Bot-${long}` }).focus();
        await page.keyboard.press('Enter');
        await expect(nobody).toHaveCount(0);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Alert rules' }),
        ).toBeFocused();

        await sendError(page, second.key, 'Cart 9 is empty');
        await expect(async () => {
            await sendAlerts();
            expect(hook.alerts).toHaveLength(2);
        }).toPass();
        expect(hook.alerts[1]).toMatchObject({
            type: 'issue.new',
            project: { name },
        });

        // 4. The setup guide adds a new channel, and shows it with its test.
        await removeChannels(page, second.id);
        await page.goto(`/projects/${second.id}/first-event`);
        const target = page.getByLabel('Slack, Discord or other webhook URL');
        await target.fill(hook.url);
        await target.press('Enter');
        const channels = page.getByRole('list', {
            name: 'The channels of the alerts',
        });
        await expect(channels).toBeFocused();
        await expect(
            page.getByText(
                `Channel added. It gets the alerts of these rules: New issues (${name}).`,
            ),
        ).toBeVisible();
        await expect(nobody).toHaveCount(0);
        await page.getByRole('button', { name: 'Done' }).click();
        await expect(channels).toBeFocused();
        expect(await page.content()).not.toContain(TOKEN);
        await channels
            .getByRole('button', { name: /^Send a test to \d/ })
            .click();
        await expect.poll(() => hook.alerts.length).toBe(3);
        await expectNoAxeViolations(page);
    } finally {
        hook.close();
    }
});
