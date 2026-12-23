import { expect, test, type Page, type Request } from '@playwright/test';

import { checkEveryViewport, fixtures, logInOnce } from './fixtures';
import { servers } from './servers';

/**
 * The setup of the GitHub App, with the real clicks from the Integrations
 * page. The browser enforces the CSP of the document that it loaded, and an
 * Inertia visit does not load a new document. A test that reads only the
 * response header, or that opens the page with `page.goto`, does not find a
 * post that the CSP blocks.
 *
 * No request goes to GitHub. `fakeGithub` answers in the browser, and
 * `playwright.config.ts` gives the browser no other host.
 */
const main = servers.main.url;

/** Answers each request to GitHub, and gives the requests. */
async function fakeGithub(page: Page): Promise<Request[]> {
    const requests: Request[] = [];

    await page.context().route('https://github.com/**', async (route) => {
        requests.push(route.request());
        await route.fulfill({
            contentType: 'text/html',
            body: '<!doctype html><title>GitHub</title><h1>Fake GitHub</h1>',
        });
    });

    return requests;
}

function continueButton(page: Page) {
    return page.getByRole('button', { name: 'Continue to GitHub' });
}

/**
 * Activates the button with the keyboard. After a post that the CSP blocks,
 * `click` waits for a navigation that never comes.
 */
async function pressContinue(page: Page): Promise<void> {
    await continueButton(page).focus();
    await page.keyboard.press('Enter');
}

async function openIntegrations(page: Page): Promise<void> {
    await logInOnce(page, fixtures().users.instanceOwner);
    await page.goto('/projects');
    await page.getByRole('link', { name: 'Integrations' }).click();
    await expect(
        page.getByRole('heading', { level: 1, name: 'Integrations' }),
    ).toBeVisible();
}

/** The clicks from the Projects page to the page before GitHub. */
async function startSetup(page: Page): Promise<void> {
    await openIntegrations(page);
    await page.getByLabel('GitHub organization', { exact: true }).fill('acme');
    await page.getByRole('button', { name: 'Create the GitHub App' }).click();
    await expect(
        page.getByRole('heading', { level: 1, name: 'Create the GitHub App' }),
    ).toBeVisible();
}

test.describe('the setup of the GitHub App', () => {
    test('posts the manifest to GitHub after the clicks from the Integrations page', async ({
        page,
    }) => {
        const github = await fakeGithub(page);
        await startSetup(page);
        await pressContinue(page);

        await expect(
            page.getByRole('heading', { name: 'Fake GitHub' }),
        ).toBeVisible();
        expect(github).toHaveLength(1);
        expect(github[0].method()).toBe('POST');
        expect(github[0].url()).toMatch(
            /^https:\/\/github\.com\/organizations\/acme\/settings\/apps\/new\?state=\w{40}$/,
        );
        const manifest = JSON.parse(
            new URLSearchParams(github[0].postData() ?? '').get('manifest') ??
                '',
        );
        expect(manifest.redirect_url).toBe(
            `${main}/integrations/github/app/callback`,
        );

        // Back from GitHub shows the page again, and the button works again.
        await page.goBack();
        await pressContinue(page);
        await expect(
            page.getByRole('heading', { name: 'Fake GitHub' }),
        ).toBeVisible();
        expect(github).toHaveLength(2);
    });

    test('Cancel goes back to a page whose CSP has no GitHub host', async ({
        page,
    }) => {
        await startSetup(page);

        const document = page.waitForResponse(
            (response) => response.url() === `${main}/integrations`,
        );
        await page.getByRole('link', { name: 'Cancel' }).click();
        const response = await document;

        expect(response.request().resourceType()).toBe('document');
        expect(response.headers()['content-security-policy']).toContain(
            `form-action 'self' ${main};`,
        );
    });

    test('says that the browser blocked GitHub, and a reload corrects it', async ({
        page,
    }) => {
        const github = await fakeGithub(page);
        await startSetup(page);

        // A document of another page keeps its strict CSP. Back then shows
        // the page before GitHub from the history, in that document.
        const members = page.getByRole('heading', {
            level: 1,
            name: 'Members',
        });
        await page.getByRole('link', { name: 'Members' }).click();
        await expect(members).toBeVisible();
        await page.reload();
        await expect(members).toBeVisible();
        await page.goBack();
        await pressContinue(page);

        const problem = page.getByRole('alert').filter({
            hasText: 'The browser did not open GitHub.',
        });
        await expect(problem).toBeVisible();
        expect(github).toHaveLength(0);

        await problem.getByRole('button', { name: 'Reload the page' }).click();
        await expect(problem).toBeHidden();
        await pressContinue(page);
        await expect(
            page.getByRole('heading', { name: 'Fake GitHub' }),
        ).toBeVisible();
    });

    test('stops when the setup expired', async ({ page }) => {
        const github = await fakeGithub(page);
        await page.clock.install();
        await startSetup(page);
        await page.clock.fastForward('10:01');

        await expect(page.getByText('This page expired.')).toBeVisible();
        await expect(continueButton(page)).toBeDisabled();
        expect(github).toHaveLength(0);

        await page.getByRole('link', { name: 'Start again' }).click();
        await expect(
            page.getByRole('button', { name: 'Create the GitHub App' }),
        ).toBeVisible();
    });

    test('keeps the end of the setup after a sidebar link and Back', async ({
        page,
    }) => {
        await page.clock.install();
        await startSetup(page);
        const end = page.getByText(/Finish before \d+:\d\d [AP]M\./);
        const text = (await end.textContent()) ?? '';

        await page.clock.fastForward('06:00');
        await page.getByRole('link', { name: 'Members' }).click();
        await expect(
            page.getByRole('heading', { level: 1, name: 'Members' }),
        ).toBeVisible();
        await page.goBack();
        await expect(end).toHaveText(text);
        await expect(continueButton(page)).toBeEnabled();

        await page.clock.fastForward('04:01');
        await expect(page.getByText('This page expired.')).toBeVisible();
        await expect(continueButton(page)).toBeDisabled();
    });

    test('says what to do when GitHub sends the browser back too late', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.instanceOwner);
        await page.goto('/integrations/github/app/callback?code=x&state=x');

        await expect(
            page.getByRole('alert').filter({
                hasText: 'The setup of the GitHub App expired or is not valid.',
            }),
        ).toContainText('delete it on GitHub');
        await expect(page.locator('li[aria-current="step"]')).toContainText(
            'Create the GitHub App',
        );
    });

    test('opens the repository settings of the next project', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto('/integrations');
        await page
            .getByRole('link', { name: /^Pick the repository of / })
            .click();

        const heading = page.getByRole('heading', { name: 'Repository' });
        await expect(heading).toBeInViewport();
        await expect(heading).toBeFocused();
    });

    test('looks correct at each width, in light and dark', async ({ page }) => {
        test.slow();
        await openIntegrations(page);
        await checkEveryViewport(page, 'github-setup-steps');

        await page.setViewportSize({ width: 1280, height: 800 });
        await startSetup(page);
        await checkEveryViewport(page, 'github-setup-manifest');
    });
});
