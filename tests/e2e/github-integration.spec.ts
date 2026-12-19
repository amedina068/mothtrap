import { expect, test, type Page } from '@playwright/test';

import { checkEveryViewport, fixtures, logInOnce, pageProps } from './fixtures';

/**
 * The GitHub records of the e2e seed (`src/console/e2e_github.rs`). The
 * seed writes the rows that the jobs and the webhook write, so no test
 * calls GitHub or Linear.
 */
function storefront(): number {
    const project = fixtures().projects.find(
        ({ name }) => name === 'Storefront',
    );

    if (!project) {
        throw new Error('The e2e seed has no Storefront project.');
    }

    return project.id;
}

function main(page: Page) {
    return page.getByRole('main');
}

async function openIssue(page: Page): Promise<void> {
    await logInOnce(page, fixtures().users.owner);
    await page.goto(
        `/projects/${storefront()}/issues/${fixtures().github.issue}`,
    );
    await expect(page.getByRole('heading', { level: 1 })).toContainText(
        "Cannot read properties of undefined (reading 'total')",
    );
}

type ActivityProp = {
    type: string;
    data: Record<string, unknown> | null;
}[];

test.describe('GitHub on the issue page', () => {
    test('shows the code link, the suspect commits, the fix commits and the tickets', async ({
        page,
    }) => {
        await openIssue(page);
        const { release, releaseSha } = fixtures().github;

        // The code link opens the file at the commit of the release.
        const trace = main(page).getByRole('region', { name: 'Stack trace' });
        await expect(
            trace.getByRole('link', {
                name: 'Open resources/js/lib/cart.ts line 42 on GitHub',
            }),
        ).toHaveAttribute(
            'href',
            `https://github.com/acme/shop/blob/${releaseSha}/resources/js/lib/cart.ts#L42`,
        );

        // The suspect commits card, with the text of GitHub as text.
        const suspects = main(page).getByRole('region', {
            name: 'Suspect commits',
        });
        await expect(
            suspects.getByText('Read the total from the cart summary'),
        ).toBeVisible();
        await expect(
            suspects.getByRole('link', { name: /7b823eb/ }),
        ).toHaveAttribute(
            'href',
            'https://github.com/acme/shop/commit/7b823ebd1843bd6ae562ec38c474b4ec33c7593d',
        );

        // The activity rows of the commits. The webhook resolved the issue
        // in the next release, then the deploy scan moved it to the release.
        const activity = main(page).getByRole('region', { name: 'Activity' });
        await expect(
            activity.getByText(
                `Mothtrap resolved the issue in the next release after ${release} with commit 45df58f in acme/shop`,
            ),
        ).toBeVisible();
        await expect(
            activity.getByText(
                `Mothtrap resolved the issue in ${release} with commit 05fd318 in acme/shop`,
            ),
        ).toBeVisible();
        await expect(
            activity.getByText(
                'Mothtrap referenced the issue in commit 1273a15 in acme/shop',
            ),
        ).toBeVisible();

        const props = await pageProps<{ activity: ActivityProp }>(page);
        const byCommit = props.activity.filter(
            (item) => item.type === 'resolved_by_commit',
        );
        expect(
            byCommit.map((item) => item.data?.next_release ?? false),
        ).toEqual([false, true]);
        expect(byCommit.map((item) => item.data?.release)).toEqual([
            release,
            release,
        ]);

        // The fix commits: two pushes, the deploy scan and the pull request.
        const fixedBy = main(page).getByRole('region', {
            name: 'Fixed by commits',
        });
        await expect(fixedBy.getByRole('listitem')).toHaveCount(4);
        await expect(
            fixedBy.getByText('Push · @ada · acme/shop', { exact: true }),
        ).toHaveCount(2);
        await expect(
            fixedBy.getByText('Pull request #57 · @ada · acme/shop', {
                exact: true,
            }),
        ).toBeVisible();
        await expect(
            fixedBy.getByText(
                `Deploy scan · @ada · acme/shop · Release ${release}`,
                { exact: true },
            ),
        ).toBeVisible();

        // The GitHub and the Linear ticket.
        const tickets = main(page).getByRole('group', { name: 'Tickets' });
        await expect(
            tickets.getByRole('link', { name: 'acme/shop#57' }),
        ).toHaveAttribute('href', 'https://github.com/acme/shop/issues/57');
        await expect(
            tickets.getByRole('link', { name: 'ENG-42' }),
        ).toHaveAttribute('href', 'https://linear.app/acme/issue/ENG-42');

        await checkEveryViewport(page, 'issue-github');
    });

    test('switches between the original and the minified frames', async ({
        page,
    }) => {
        await openIssue(page);

        const trace = main(page).getByRole('region', { name: 'Stack trace' });
        await expect(
            trace.getByText('cartTotal', { exact: true }),
        ).toBeVisible();

        await trace
            .getByRole('button', { name: 'Show minified frames' })
            .click();
        await expect(trace.getByText('cartTotal', { exact: true })).toHaveCount(
            0,
        );
        await expect(
            trace.getByText('n', { exact: true }).first(),
        ).toBeVisible();
        // A minified frame has no code link.
        await expect(
            trace.getByRole('link', { name: /on GitHub$/ }),
        ).toHaveCount(0);

        await checkEveryViewport(page, 'issue-github-minified');

        await trace
            .getByRole('button', { name: 'Show original frames' })
            .click();
        await expect(
            trace.getByText('cartTotal', { exact: true }),
        ).toBeVisible();
    });
});

test.describe('GitHub in the project settings', () => {
    test('shows the state of the webhook and of the deploy scan', async ({
        page,
    }) => {
        await logInOnce(page, fixtures().users.owner);
        await page.goto(`/projects/${storefront()}/settings`);
        await expect(
            page.getByRole('heading', { level: 1, name: 'Settings' }),
        ).toBeVisible();

        const repository = main(page).getByRole('region', {
            name: 'Repository',
        });
        await expect(
            repository.locator('dt', { hasText: 'Last webhook' }),
        ).toBeVisible();
        // The webhook of the seeded app is not active.
        await expect(
            repository.locator('dt:has-text("Last webhook") + dd'),
        ).toHaveText('Never');
        await expect(
            repository.getByText(
                'If GitHub cannot reach this instance, resolve by commit uses deploys only.',
                { exact: false },
            ),
        ).toBeVisible();
        // The newest deploy with a commit went to production.
        await expect(
            repository.locator('dt:has-text("Last deploy with a commit") + dd'),
        ).toContainText('in production');

        await checkEveryViewport(page, 'settings-repository');
    });
});

test.describe('the release page', () => {
    test('shows the deploys and the source maps', async ({ page }) => {
        await logInOnce(page, fixtures().users.owner);
        const { release, releaseId, releaseSha } = fixtures().github;
        await page.goto(`/projects/${storefront()}/releases/${releaseId}`);
        await expect(
            page.getByRole('heading', { level: 1, name: release }),
        ).toBeVisible();

        const deploys = main(page).getByRole('region', { name: 'Deploys' });
        for (const environment of ['production', 'staging']) {
            const row = deploys
                .getByRole('row')
                .filter({ hasText: environment });
            await expect(
                row.getByRole('link', { name: /b82e440/ }),
            ).toHaveAttribute(
                'href',
                `https://github.com/acme/shop/commit/${releaseSha}`,
            );
        }

        const maps = main(page).getByRole('region', { name: 'Source maps' });
        await expect(maps.getByText(/^2 files,/)).toBeVisible();
        for (const name of [
            '~/build/assets/app-3f9c2a1b.js.map',
            '~/build/assets/vendor-91d0e4c7.js.map',
        ]) {
            await expect(maps.getByRole('cell', { name })).toBeVisible();
        }

        await checkEveryViewport(page, 'release-github');
    });
});
