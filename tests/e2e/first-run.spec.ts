import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import path from 'node:path';

import { expect, test, type Page } from '@playwright/test';

import { expectNoAxeViolations } from './fixtures';
import { binary, servers } from './servers';

/**
 * The first-run journey on a new instance (T-079): Setup, create a
 * project, the setup guide, the first event, the default alert rule with
 * the mail note, and an email channel test with MAIL_MAILER=log. It runs
 * on the first-run server of tests/e2e/servers.ts, not on the demo data.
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
        await page.getByLabel('Confirm password').fill(OWNER.password);
        await page.getByRole('button', { name: 'Create the instance' }).click();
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
    const projectId = Number(
        /\/projects\/(\d+)\/first-event$/.exec(page.url())?.[1],
    );
    expect(projectId).toBeGreaterThan(0);
    await expectNoAxeViolations(page);

    // 4. The first event arrives, and the live poll shows it.
    sendFirstEvent(projectId);
    await expect(
        page.getByRole('status').filter({ hasText: 'First event received' }),
    ).toBeVisible();
    await page.getByRole('link', { name: 'Open the issue' }).click();
    await heading(page, /Invoice 1042 has no customer email/);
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

    // 6. Add an email channel and send a test: logged, not sent.
    await nobody.getByRole('link', { name: 'Add a channel' }).click();
    await heading(page, 'Notification channels');
    const channel = `On-call ${Date.now()}`;
    await page.getByRole('button', { name: 'Add a channel' }).first().click();
    const dialog = page.getByRole('dialog', { name: 'Add a channel' });
    await dialog.getByLabel('Type').selectOption('email');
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

    // 7. The email goes to the log, so the setup guide asks for a webhook.
    // The webhook joins the rules that have only the email channel.
    await page.goto(`/projects/${projectId}/first-event`);
    const target = page.getByLabel('Slack or Discord webhook URL');
    await target.fill('oncall@example.com');
    await target.press('Enter');
    await expect(target).toHaveAccessibleDescription(
        /This server does not send email\. Enter a webhook URL\./,
    );
    await expectNoAxeViolations(page);
    const token = 'first-run-secret-token';
    await target.fill(`https://hooks.slack.com/services/T0/B0/${token}`);
    await target.press('Enter');
    const channels = page.getByRole('list', {
        name: 'The channels of the alerts',
    });
    await expect(channels).toBeFocused();
    await expect(
        channels.getByRole('button', { name: 'Send a test to Slack' }),
    ).toBeVisible();
    expect(await page.content()).not.toContain(token);
    await expectNoAxeViolations(page);

    await page.goto(`/projects/${projectId}/issues`);
    await heading(page, 'Issues');
    await expect(nobody).toHaveCount(0);
});
