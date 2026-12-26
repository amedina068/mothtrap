import { expect, test, type Page } from '@playwright/test';

import {
    checkEveryViewport,
    expectNoAxeViolations,
    fixtures,
    logInOnce,
} from '../fixtures';

/** Opens the page. It confirms the password when the app asks. */
async function goToAgents(page: Page): Promise<void> {
    await page.goto('/settings/agents');

    if (page.url().endsWith('/user/confirm-password')) {
        await page
            .getByLabel('Password', { exact: true })
            .fill(fixtures().password);
        await page
            .getByRole('button', { name: 'Confirm the password' })
            .click();
        await expect(page).toHaveURL(/\/settings\/agents$/);
    }

    await expect(
        page.getByRole('heading', { level: 1, name: 'AI agents (MCP)' }),
    ).toBeVisible();
}

test('a member connects an agent with the keyboard only', async ({ page }) => {
    await page.addInitScript(() => {
        (
            window as Window & { __MOTHTRAP_LIVE_POLL_MS__?: number }
        ).__MOTHTRAP_LIVE_POLL_MS__ = 300;
    });
    await logInOnce(page, fixtures().users.member);
    await goToAgents(page);
    await expect(page).toHaveTitle('AI agents (MCP) - Mothtrap');
    await checkEveryViewport(page, 'settings-agents');

    // The arrow keys choose the agent.
    await page.getByRole('tab', { name: 'Claude Code' }).focus();
    await page.keyboard.press('ArrowRight');
    await expect(page.getByText(/^codex mcp add mothtrap/)).toBeVisible();
    await page.keyboard.press('ArrowLeft');
    await expect(page.getByText(/^claude mcp add --scope user/)).toBeVisible();

    // One double press makes one token.
    const button = page.getByRole('button', {
        name: 'Make a token for Claude Code',
    });
    // With no token, there is nothing to copy in step 2.
    const copy = page.getByRole('button', { name: 'Copy the code of step 2' });
    await expect(copy).toHaveCount(0);

    let posts = 0;
    page.on('request', (request) => {
        posts += request.method() === 'POST' ? 1 : 0;
    });
    await button.focus();
    await page.keyboard.press('Enter');
    await page.keyboard.press('Enter');
    await expect(page.getByText(/Your new token is in step 2/)).toBeFocused();
    expect(posts).toBe(1);
    await expect(copy).toBeVisible();

    const line =
        (await page
            .getByRole('group', { name: 'Code of step 2' })
            .textContent()) ?? '';
    const value = /^export MOTHTRAP_TOKEN='(\d+\|[A-Za-z0-9]{48})'$/.exec(
        line,
    )?.[1];
    expect(value).toBeTruthy();
    await expect(page.getByText(/Mothtrap waits for the agent/)).toBeVisible();
    await checkEveryViewport(page, 'settings-agents-token');

    // The agent uses the token, and the page says so with no reload.
    const answer = await page.request.post('/mcp', {
        headers: {
            authorization: `Bearer ${value}`,
            accept: 'application/json, text/event-stream',
        },
        data: { jsonrpc: '2.0', id: 1, method: 'tools/list' },
    });
    expect(answer.status()).toBe(200);
    await expect(page.getByText(/^Connected\./)).toBeVisible();
    await expectNoAxeViolations(page);

    await page.reload();
    await expect(page.getByText(value ?? '')).toHaveCount(0);
    await expect(
        page.getByRole('listitem').filter({ hasText: /^Claude CodeLast used/ }),
    ).toBeVisible();
});

test('the page says what to do when the agent does not connect', async ({
    page,
}) => {
    await page.clock.install();
    await logInOnce(page, fixtures().users.member);
    await goToAgents(page);
    await page.getByRole('tab', { name: 'Codex' }).click();
    await page.getByRole('button', { name: 'Make a token for Codex' }).click();
    await expect(page.getByText(/^export MOTHTRAP_CODEX_TOKEN=/)).toBeVisible();

    const status = page
        .getByRole('status')
        .filter({ hasText: /waits for|did not use/ });
    await expect(status).not.toContainText('codex mcp list');
    await page.clock.runFor(61_000);
    await expect(status).toContainText('codex mcp list');
    await checkEveryViewport(page, 'settings-agents-help');

    await page.clock.runFor(5 * 60_000);
    await expect(status).toContainText('did not use its token');
    await page.getByRole('button', { name: 'Check again' }).click();
    await expect(status).toContainText('Mothtrap waits for the agent');
    await expect(status).toBeFocused();
});

test('the user menu and Integrations link to the agents page', async ({
    page,
}) => {
    await logInOnce(page, fixtures().users.member);
    await goToAgents(page);
    await page.goto('/integrations');
    await page
        .getByRole('main')
        .getByRole('link', { name: 'AI agents (MCP)' })
        .click();
    await expect(page).toHaveURL(/\/settings\/agents$/);

    await page.goto('/integrations');
    await page
        .getByRole('button', { name: fixtures().users.member.name })
        .click();
    await page.getByRole('menuitem', { name: 'AI agents (MCP)' }).click();
    await expect(page).toHaveURL(/\/settings\/agents$/);
});

test('the token page links to the agents page', async ({ page }) => {
    await logInOnce(page, fixtures().users.member);
    await goToAgents(page);
    await page
        .getByRole('navigation', { name: 'Account' })
        .getByRole('link', { name: 'API tokens' })
        .click();
    await page
        .getByRole('main')
        .getByRole('paragraph')
        .getByRole('link', { name: 'AI agents (MCP)' })
        .click();
    await expect(page).toHaveURL(/\/settings\/agents$/);
});
