import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { FixedBy } from '@/components/issues/detail/FixedBy';
import type { CommitReference } from '@/types/issues';

function reference(overrides: Partial<CommitReference> = {}): CommitReference {
    return {
        sha: '1111111111111111111111111111111111111111',
        short_sha: '1111111',
        repository: 'acme/shop',
        url: 'https://github.com/acme/shop/commit/1111111111111111111111111111111111111111',
        message: 'Fix the refund',
        author_login: 'ada',
        source: 'deploy_scan',
        pull_request_number: null,
        release: 'shop@1.1',
        created_at: '2026-12-18T10:00:00Z',
        ...overrides,
    };
}

describe('FixedBy', () => {
    it('shows nothing with no commit', () => {
        const { container } = render(<FixedBy commits={[]} />);

        expect(container).toBeEmptyDOMElement();
    });

    it('links the commit and shows its facts', () => {
        render(<FixedBy commits={[reference()]} />);

        expect(
            screen.getByRole('heading', { name: 'Fixed by commits' }),
        ).toBeInTheDocument();
        expect(screen.getByRole('link', { name: /1111111/ })).toHaveAttribute(
            'href',
            'https://github.com/acme/shop/commit/1111111111111111111111111111111111111111',
        );
        expect(screen.getByText('Fix the refund')).toBeInTheDocument();
        expect(
            screen.getByText(
                'Deploy scan · @ada · acme/shop · Release shop@1.1',
            ),
        ).toBeInTheDocument();
    });

    it('shows the short form of a release that is a commit id', () => {
        render(
            <FixedBy
                commits={[reference({ release: 'a1b2c3d4'.repeat(5) })]}
            />,
        );

        expect(screen.getByText(/· Release a1b2c3d$/)).toBeInTheDocument();
    });

    it('shows the message of GitHub as text', () => {
        const { container } = render(
            <FixedBy
                commits={[
                    reference({ message: '<img src=x onerror=alert(1)>' }),
                ]}
            />,
        );

        expect(
            screen.getByText('<img src=x onerror=alert(1)>'),
        ).toBeInTheDocument();
        expect(container.querySelector('img')).toBeNull();
    });

    it('names the source of each commit', () => {
        render(
            <FixedBy
                commits={[
                    reference({
                        sha: 'a'.repeat(40),
                        source: 'push',
                        author_login: null,
                        release: null,
                    }),
                    reference({
                        sha: 'b'.repeat(40),
                        source: 'pull_request',
                        pull_request_number: 57,
                        author_login: null,
                        release: null,
                    }),
                ]}
            />,
        );

        expect(screen.getByText('Push · acme/shop')).toBeInTheDocument();
        expect(
            screen.getByText('Pull request #57 · acme/shop'),
        ).toBeInTheDocument();
    });

    it('shows a URL that is not https as no link', () => {
        render(
            <FixedBy commits={[reference({ url: 'javascript:alert(1)' })]} />,
        );

        expect(screen.queryByRole('link')).toBeNull();
        expect(screen.getByText('1111111')).toBeInTheDocument();
    });
});
