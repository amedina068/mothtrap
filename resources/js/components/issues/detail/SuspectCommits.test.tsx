import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
    SuspectCommitsCard,
    reasonText,
} from '@/components/issues/detail/SuspectCommits';
import { resetInertiaMock, visits } from '@/test/inertia-mock';
import type { SuspectCommit, SuspectCommits } from '@/types/issues';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

function commit(overrides: Partial<SuspectCommit> = {}): SuspectCommit {
    return {
        sha: '1111111111111111111111111111111111111111',
        short_sha: '1111111',
        url: 'https://github.com/acme/shop/commit/1111111111111111111111111111111111111111',
        repository: 'acme/shop',
        message: 'Charge the card twice',
        author_name: 'Ada Lovelace',
        author_login: 'ada',
        committed_at: '2026-12-15T10:00:00Z',
        file_path: 'app/Services/Payments.php',
        line: 44,
        reasons: [
            {
                kind: 'release_diff',
                path: 'app/Services/Payments.php',
                line: null,
                release: 'shop@1.1+cccc333',
            },
        ],
        ...overrides,
    };
}

function suspects(overrides: Partial<SuspectCommits> = {}): SuspectCommits {
    return {
        status: 'found',
        message: null,
        checked_at: '2026-12-15T10:05:00Z',
        commits: [commit()],
        can_refresh: true,
        ...overrides,
    };
}

function renderCard(value: SuspectCommits) {
    return render(
        <SuspectCommitsCard suspects={value} projectId={4} issueId={9} />,
    );
}

beforeEach(() => {
    resetInertiaMock();
});

describe('SuspectCommitsCard', () => {
    it('shows a commit with its link, author and reason', () => {
        renderCard(suspects());

        expect(
            screen.getByRole('region', { name: 'Suspect commits' }),
        ).toBeInTheDocument();
        expect(screen.getByRole('link', { name: /1111111/ })).toHaveAttribute(
            'href',
            'https://github.com/acme/shop/commit/1111111111111111111111111111111111111111',
        );
        expect(screen.getByText('Charge the card twice')).toBeInTheDocument();
        expect(screen.getByText(/Ada Lovelace \(@ada\)/)).toBeInTheDocument();
        expect(
            screen.getByText(
                'Changed app/Services/Payments.php in release shop@1.1+cccc333',
            ),
        ).toBeInTheDocument();
    });

    it('shows a commit message with HTML as text', () => {
        const { container } = renderCard(
            suspects({
                commits: [
                    commit({
                        message: '<img src=x onerror=alert(1)>',
                        author_name: '<b>Eve</b>',
                        author_login: null,
                    }),
                ],
            }),
        );

        expect(
            screen.getByText('<img src=x onerror=alert(1)>'),
        ).toBeInTheDocument();
        expect(screen.getByText(/<b>Eve<\/b>/)).toBeInTheDocument();
        expect(container.querySelector('img')).toBeNull();
        expect(container.querySelector('b')).toBeNull();
    });

    it('shows no link for a URL that is not https', () => {
        renderCard(
            suspects({
                commits: [commit({ url: 'javascript:alert(1)' })],
            }),
        );

        expect(screen.queryByRole('link')).toBeNull();
        expect(screen.getByText('1111111')).toBeInTheDocument();
    });

    it('shows the text of a state with no commit', () => {
        renderCard(
            suspects({
                status: 'no_commit',
                commits: [],
                message:
                    'Mothtrap cannot find the commit of release 2026.12.18. Send deploys with a commit, or use the commit SHA as the release name.',
            }),
        );

        expect(
            screen.getByText(/cannot find the commit of release 2026.12.18/),
        ).toBeInTheDocument();
    });

    it('starts a new lookup with the button', () => {
        renderCard(suspects({ status: 'none', commits: [], message: 'None.' }));

        fireEvent.click(
            screen.getByRole('button', { name: 'Find suspect commits' }),
        );

        expect(visits.at(-1)).toMatchObject({
            url: '/projects/4/issues/9/suspects',
            method: 'post',
        });
    });

    it('hides the button when the viewer cannot start a lookup', () => {
        renderCard(
            suspects({
                status: 'no_installation',
                commits: [],
                message:
                    'Connect GitHub on the Integrations page to see suspect commits.',
                can_refresh: false,
            }),
        );

        expect(screen.queryByRole('button')).toBeNull();
    });

    it('writes the text of each reason', () => {
        expect(
            reasonText({
                kind: 'blame',
                path: 'app/Cart.php',
                line: 44,
                release: null,
            }),
        ).toBe('Last changed line 44 of app/Cart.php');
        expect(
            reasonText({
                kind: 'release_diff',
                path: 'app/Cart.php',
                line: null,
                release: 'a1b2c3d4'.repeat(5),
            }),
        ).toBe('Changed app/Cart.php in release a1b2c3d');
    });
});
