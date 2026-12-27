import { createHmac } from 'node:crypto';
import { readFileSync } from 'node:fs';
import path from 'node:path';

import AxeBuilder from '@axe-core/playwright';
import {
    expect,
    type APIResponse,
    type BrowserContext,
    type Page,
} from '@playwright/test';

/**
 * The records that `mothtrap e2e:seed` writes on top of the demo data
 * (`src/console/demo_data.rs`).
 * Every user has the same password.
 *
 * - owner: the demo owner of "Example Inc" with 2 projects.
 * - member: a member of "Example Inc". Not an admin, so the project
 *   settings, the keys and the members pages are read-only for this user.
 *   No role is read-only for issues yet: every member can change them.
 * - twoFactor: 2 users with two-factor authentication on. The first one is
 *   a member of "Example Inc". A login uses up the code of the current
 *   window, so a test retry takes the second user. Make the code from
 *   `secret` (base32, TOTP, 30 seconds, 6 digits). `loginLink` is a
 *   one-time login link (a path).
 * - noProjects: the owner of an organization with no project.
 * - instanceOwner: the owner of the instance and of "Setup Example", an
 *   organization with one project ("Checkout") and no GitHub installation.
 *   The other users are not the instance owner.
 * - resets: 2 users with a valid password reset `token`. A reset uses up
 *   the token, so a test retry takes the next user.
 * - unverified: a user who did not verify the email address. After the
 *   login, each page sends this user to the verify email page.
 * - issues.muted: a muted issue of the Storefront project.
 * - issues.javascriptUrl: an issue whose event has `javascript:` URLs in
 *   `request.url` and in the Referer header.
 * - issues.systemFrames: an issue whose trace has 12 system frames and
 *   1 in-app frame.
 * - github: the GitHub App of github.com with no active webhook, an
 *   installation of "Example Inc" and the repository link `acme/shop` of
 *   Storefront (`src/console/e2e_github.rs`). `github.issue` is a
 *   JavaScript issue of `github.release` with source-mapped frames, suspect
 *   commits, commit references and a GitHub and a Linear ticket. The
 *   release has two deploys and two source maps. No test calls GitHub or
 *   Linear.
 */
export type E2eUser = { email: string; name: string };

export type E2eFixtures = {
    password: string;
    users: {
        owner: E2eUser;
        member: E2eUser;
        twoFactor: (E2eUser & { secret: string; loginLink: string })[];
        noProjects: E2eUser;
        instanceOwner: E2eUser;
        resets: (E2eUser & { token: string })[];
        unverified: E2eUser;
    };
    projects: { id: number; name: string }[];
    issues: { muted: number; javascriptUrl: number; systemFrames: number };
    github: {
        issue: number;
        releaseId: number;
        release: string;
        releaseSha: string;
    };
};

/** The TOTP code of a base32 secret: SHA-1, 30 seconds, 6 digits. */
export function totp(secret: string, at = Date.now()): string {
    const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
    const bits = [...secret.replace(/[\s=]/g, '').toUpperCase()]
        .map((char) => alphabet.indexOf(char).toString(2).padStart(5, '0'))
        .join('');
    const key = Buffer.from(
        (bits.match(/.{8}/g) ?? []).map((byte) => parseInt(byte, 2)),
    );
    const counter = Buffer.alloc(8);
    counter.writeBigUInt64BE(BigInt(Math.floor(at / 30_000)));
    const hmac = createHmac('sha1', key).update(counter).digest();
    const offset = hmac[hmac.length - 1] & 0xf;
    const code = (hmac.readUInt32BE(offset) & 0x7fffffff) % 1_000_000;

    return String(code).padStart(6, '0');
}

let cached: E2eFixtures | undefined;

export function fixtures(): E2eFixtures {
    cached ??= JSON.parse(
        readFileSync(path.resolve('tests/e2e/.state/fixtures.json'), 'utf8'),
    ) as E2eFixtures;

    return cached;
}

/** The Inertia props of the page that the browser shows now. */
export async function pageProps<T>(page: Page): Promise<T> {
    const json = await page.evaluate(
        () => document.querySelector('script[data-page]')?.textContent,
    );

    return (JSON.parse(json ?? '{}') as { props: T }).props;
}

/**
 * Sends a JSON request as the signed-in user, with the CSRF header. It
 * does not follow a redirect.
 */
export async function sendJson(
    page: Page,
    method: 'POST' | 'PATCH' | 'DELETE',
    url: string,
    data: Record<string, unknown>,
): Promise<APIResponse> {
    return page.request.fetch(url, {
        method,
        headers: await jsonHeaders(page),
        data,
        maxRedirects: 0,
    });
}

/**
 * "axe clean": zero violations for these tags, with no disabled rule. An
 * `exclude` needs a comment and an issue link.
 */
export const AXE_TAGS = ['wcag2a', 'wcag2aa', 'wcag21aa', 'best-practice'];

/**
 * Waits until no finite animation or transition runs. A color transition
 * that runs during a scan gives a false contrast error. A cancelled
 * transition rejects `finished`, and a new one can start in its place. The
 * browser does not advance a transition in a closed `details`, so it never
 * ends, and axe does not read that part.
 */
async function waitForAnimations(page: Page): Promise<void> {
    await page.evaluate(async () => {
        const running = () =>
            document
                .getAnimations()
                .filter(
                    (animation) =>
                        animation.playState === 'running' &&
                        animation.effect instanceof KeyframeEffect &&
                        animation.effect.target?.checkVisibility() &&
                        animation.effect?.getComputedTiming().endTime !==
                            Infinity,
                );

        for (let list = running(); list.length > 0; list = running()) {
            await Promise.allSettled(
                list.map((animation) => animation.finished),
            );
        }
    });
}

export async function expectNoAxeViolations(page: Page): Promise<void> {
    await waitForAnimations(page);

    const results = await new AxeBuilder({ page }).withTags(AXE_TAGS).analyze();
    const violations = results.violations.map((violation) => ({
        rule: violation.id,
        help: violation.help,
        targets: violation.nodes.map((node) => node.target.join(' ')),
    }));

    expect(violations, `axe violations on ${page.url()}`).toEqual([]);
}

/**
 * axe on an open menu, with the same tags. Radix puts the menu in a portal
 * at the end of <body>, outside the landmarks, and the menu button points
 * to it with aria-controls. So scan the menu only, and run the full page
 * scan with the menu closed. Open the menu with `modal={false}`: a modal
 * menu hides the page from screen readers, and the page scan then fails.
 */
export async function expectMenuAxeClean(page: Page): Promise<void> {
    await waitForAnimations(page);

    const results = await new AxeBuilder({ page })
        .withTags(AXE_TAGS)
        .include('[role="menu"]')
        .analyze();

    expect(
        results.violations.map((violation) => violation.id),
        `axe violations in the menu on ${page.url()}`,
    ).toEqual([]);
}

export const VIEWPORTS = [360, 1280] as const;
export const COLOR_SCHEMES = ['light', 'dark'] as const;

/**
 * Sets the system color scheme, then waits for the theme to add or remove
 * the `dark` class. The class can change some milliseconds after the media
 * change. If axe runs before that, `waitForAnimations` finds no transition
 * yet, and axe reads the colors while the sheet still fades.
 */
export async function setColorScheme(
    page: Page,
    colorScheme: (typeof COLOR_SCHEMES)[number],
): Promise<void> {
    await page.emulateMedia({ colorScheme });

    if (colorScheme === 'dark') {
        await expect(page.locator('html')).toHaveClass(/\bdark\b/);
    } else {
        await expect(page.locator('html')).not.toHaveClass(/\bdark\b/);
    }
}

/**
 * Runs axe and saves a screenshot at 360 and 1280 px, in light and dark.
 * It also fails on a horizontal scroll. The screenshots go to
 * test-results/screenshots/<name>-<width>-<scheme>.png.
 */
export async function checkEveryViewport(
    page: Page,
    name: string,
): Promise<void> {
    for (const width of VIEWPORTS) {
        for (const colorScheme of COLOR_SCHEMES) {
            await page.setViewportSize({ width, height: 800 });
            await setColorScheme(page, colorScheme);

            const scrollWidth = await page.evaluate(
                () => document.documentElement.scrollWidth,
            );
            expect(scrollWidth, `horizontal scroll at ${width} px`).toBe(width);

            await expectNoAxeViolations(page);
            await page.screenshot({
                path: `test-results/screenshots/${name}-${width}-${colorScheme}.png`,
                fullPage: true,
            });
        }
    }

    await setColorScheme(page, 'light');
}

export async function logIn(page: Page, user: E2eUser): Promise<void> {
    await page.goto('/login');
    await page.getByLabel('Email address').fill(user.email);
    await page
        .getByLabel('Password', { exact: true })
        .fill(fixtures().password);
    await page.getByRole('button', { name: 'Log in' }).click();
    // A fresh login can take more than 5 s on a busy runner (B-036).
    await expect(page.getByRole('banner')).toBeVisible({ timeout: 15_000 });
}

const savedSessions = new Map<
    string,
    Awaited<ReturnType<BrowserContext['cookies']>>
>();

/**
 * Logs in through the login page one time for each user in a worker, then
 * reuses the session cookies. Fortify allows 5 login requests per minute
 * for one email. Use this when a test needs a signed-in user, and use
 * `logIn` only to test the login itself. Do not log out of a saved session.
 */
export async function logInOnce(page: Page, user: E2eUser): Promise<void> {
    const cookies = savedSessions.get(user.email);

    if (cookies) {
        await page.context().addCookies(cookies);

        return;
    }

    await logIn(page, user);
    savedSessions.set(user.email, await page.context().cookies());
}

/**
 * Saves the current session cookies of the page as the session of `user`.
 * A password change starts a new session and ends the other sessions of
 * the user, so the session that `logInOnce` saved stops working.
 */
export async function keepSession(page: Page, user: E2eUser): Promise<void> {
    savedSessions.set(user.email, await page.context().cookies());
}

export type E2eProject = { id: number; name: string };

async function xsrfCookie(page: Page) {
    const cookies = await page.context().cookies();

    return cookies.find((cookie) => cookie.name === 'XSRF-TOKEN');
}

/**
 * The headers of a JSON request that passes the CSRF check of Laravel. With
 * no XSRF-TOKEN cookie yet, a GET request gets one. The page does not move.
 */
export async function jsonHeaders(page: Page): Promise<Record<string, string>> {
    let xsrf = await xsrfCookie(page);

    if (!xsrf) {
        await page.request.get('/projects');
        xsrf = await xsrfCookie(page);
    }

    if (!xsrf) {
        throw new Error('No XSRF-TOKEN cookie. Log in first.');
    }

    return {
        Accept: 'application/json',
        'X-XSRF-TOKEN': decodeURIComponent(xsrf.value),
    };
}

/**
 * Creates a project with a request, as the signed-in user. Delete it with
 * `deleteProject` in `test.afterEach` or in a fixture, not in a `finally`
 * block. A timeout closes the page before a `finally` block runs (B-037).
 */
export async function createProject(
    page: Page,
    name: string,
    platform: string | null = 'node',
): Promise<E2eProject> {
    const response = await page.request.post('/projects', {
        headers: await jsonHeaders(page),
        data: { name, platform },
        maxRedirects: 0,
    });
    const id = /\/projects\/(\d+)\//.exec(response.headers().location ?? '');

    if (!id) {
        throw new Error(`The project was not created: ${response.status()}`);
    }

    return { id: Number(id[1]), name };
}

/**
 * Deletes a project with a request, as the signed-in user. It reads the
 * current name from the settings page, so a test can rename the project.
 * A project that is already gone is not an error.
 */
export async function deleteProject(
    page: Page,
    project: E2eProject,
): Promise<void> {
    const settings = await page.request.get(`/projects/${project.id}/settings`);

    if (settings.status() === 404) {
        return;
    }

    const data =
        /<script data-page="app" type="application\/json">(.*?)<\/script>/s.exec(
            await settings.text(),
        );
    const name: string =
        data === null
            ? project.name
            : (JSON.parse(data[1]).props.project?.name ?? project.name);

    const response = await page.request.delete(`/projects/${project.id}`, {
        headers: await jsonHeaders(page),
        data: { confirm_name: name },
        maxRedirects: 0,
    });

    expect(response.status(), `delete project ${project.id}`).toBe(302);
}

/** A row of the `members` prop of the members page. */
export type E2eMember = { id: number; name: string; role: string };

/**
 * The Inertia page object of a GET request, as the signed-in user. The
 * browser page does not move. A flash of the last request is in `flash`.
 */
export async function pageData(
    page: Page,
    url: string,
): Promise<{ props: Record<string, unknown>; flash: Record<string, unknown> }> {
    const html = await (await page.request.get(url)).text();
    const data =
        /<script data-page="app" type="application\/json">(.*?)<\/script>/s.exec(
            html,
        );

    if (data === null) {
        throw new Error(`No page data on ${url}.`);
    }

    return JSON.parse(data[1]);
}

/** The members of the organization of the signed-in user. */
export async function members(page: Page): Promise<E2eMember[]> {
    return (await pageData(page, '/members')).props.members as E2eMember[];
}

/**
 * Opens the members page and waits for its h1 (B-025). With a user, it
 * logs in first with `logInOnce`.
 */
export async function openMembers(page: Page, user?: E2eUser): Promise<void> {
    if (user) {
        await logInOnce(page, user);
    }

    await page.goto('/members');
    await expect(
        page.getByRole('heading', { level: 1, name: 'Members' }),
    ).toBeVisible();
}

/** The row of one member on the members page. */
export function memberRow(page: Page, name: string) {
    return page
        .getByRole('list', { name: 'Members' })
        .getByRole('listitem')
        .filter({ hasText: name });
}
