import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { RepositoryLinkForm } from '@/components/projects/settings/RepositoryLinkForm';
import {
    resetInertiaMock,
    router,
    setRescuedProps,
    submitted,
} from '@/test/inertia-mock';
import type { GithubRepositories, RepositorySettings } from '@/types/projects';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const empty: RepositorySettings = { link: null, preview: null };

const github: GithubRepositories = {
    installations: [
        {
            id: 3,
            account_login: 'acme',
            web_url: 'https://github.com',
            repositories: [
                {
                    id: 9001,
                    owner: 'acme',
                    name: 'shop',
                    full_name: 'acme/shop',
                    default_branch: 'trunk',
                    private: true,
                },
            ],
            error: null,
        },
    ],
};

beforeEach(() => {
    resetInertiaMock();
});

describe('the repository picker', () => {
    it('sends the GitHub ids of the picked repository', () => {
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={empty}
                github={github}
                canUpdate
            />,
        );

        fireEvent.change(screen.getByLabelText('Repository on GitHub'), {
            target: { value: '3:9001' },
        });
        expect(screen.queryByLabelText('GitHub repository')).toBeNull();
        expect(screen.getByLabelText('Default branch')).toHaveValue('trunk');

        fireEvent.click(
            screen.getByRole('button', { name: 'Save the repository link' }),
        );

        expect(submitted.at(-1)).toMatchObject({
            owner: 'acme',
            name: 'shop',
            default_branch: 'trunk',
            github_installation_id: 3,
            github_repository_id: 9001,
        });
    });

    it('says why it has no list, and links to the Integrations page', () => {
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={empty}
                github={null}
                canUpdate
            />,
        );

        const link = screen.getByRole('link', {
            name: 'connect GitHub on the Integrations page',
        });
        expect(link).toHaveAttribute('href', '/integrations');
        expect(link.parentElement).toHaveTextContent(
            'Mothtrap has no active GitHub installation for this organization, so only the code links work. To pick the repository from a list, connect GitHub on the Integrations page.',
        );
    });

    it('keeps the typed input with no installation', () => {
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={empty}
                github={null}
                canUpdate
            />,
        );

        expect(screen.queryByLabelText('Repository on GitHub')).toBeNull();
        fireEvent.change(screen.getByLabelText('GitHub repository'), {
            target: { value: 'acme/web' },
        });
        fireEvent.click(
            screen.getByRole('button', { name: 'Save the repository link' }),
        );

        expect(submitted.at(-1)).toMatchObject({
            owner: 'acme',
            name: 'web',
            github_installation_id: null,
            github_repository_id: null,
        });
    });

    it('shows the error of an installation that GitHub did not list', () => {
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={empty}
                github={{
                    installations: [
                        {
                            ...github.installations[0],
                            repositories: [],
                            error: 'GitHub did not answer in time.',
                        },
                    ],
                }}
                canUpdate
            />,
        );

        expect(
            screen.getByText(
                'GitHub did not list the repositories of acme. GitHub did not answer in time.',
            ),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('GitHub repository')).toBeInTheDocument();
    });
});

describe('the state of resolve by commit', () => {
    const link = {
        web_url: 'https://github.com',
        owner: 'acme',
        name: 'shop',
        default_branch: 'main',
        source_root: null,
        strip_prefixes: [],
        github_repository_id: 9001,
        github_installation_id: 3,
        access_lost: false,
    };

    it('says never when no webhook and no deploy came', () => {
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={{
                    link,
                    preview: null,
                    resolve: {
                        webhook_active: false,
                        last_webhook_at: null,
                        last_deploy_at: null,
                        last_deploy_environment: null,
                        last_deploy_status: null,
                        last_deploy_detail: null,
                    },
                }}
                github={null}
                canUpdate
            />,
        );

        expect(screen.getByText('Last webhook').nextSibling).toHaveTextContent(
            'Never',
        );
        expect(
            screen.getByText('Last deploy with a commit').nextSibling,
        ).toHaveTextContent('Never');
        expect(
            screen.getByText(/resolve by commit uses deploys only/),
        ).toBeInTheDocument();
    });

    it('shows the environment and the scan text of the last deploy', () => {
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={{
                    link,
                    preview: null,
                    resolve: {
                        webhook_active: true,
                        last_webhook_at: '2026-12-18T10:00:00Z',
                        last_deploy_at: '2026-12-18T09:00:00Z',
                        last_deploy_environment: 'production',
                        last_deploy_status: 'no_previous',
                        last_deploy_detail:
                            'This is the first deploy with a commit in this environment.',
                    },
                }}
                github={null}
                canUpdate
            />,
        );

        expect(screen.getByText('in production')).toBeInTheDocument();
        expect(
            screen.getByText(
                'This is the first deploy with a commit in this environment.',
            ),
        ).toBeInTheDocument();
        expect(screen.queryByText(/uses deploys only/)).toBeNull();
    });

    it('shows nothing when the GitHub App cannot read the repository', () => {
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={{ link, preview: null, resolve: null }}
                github={null}
                canUpdate
            />,
        );

        expect(screen.queryByText('Resolve by commit')).toBeNull();
    });
});

describe('a part that did not load', () => {
    it('loads only the repository link again', () => {
        setRescuedProps(['repository']);
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={undefined}
                github={github}
                canUpdate
            />,
        );

        expect(screen.getByRole('alert')).toHaveTextContent(
            'The repository link did not load.',
        );
        expect(screen.queryByRole('status')).toBeNull();

        fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

        expect(router.reload).toHaveBeenCalledExactlyOnceWith(
            expect.objectContaining({ only: ['repository'] }),
        );
        expect(
            screen.getByRole('button', { name: 'Try again' }),
        ).toHaveAttribute('aria-busy', 'true');

        act(() => router.reload.mock.lastCall?.[0].onFinish());

        expect(
            screen.getByRole('button', { name: 'Try again' }),
        ).not.toHaveAttribute('aria-busy', 'true');
    });

    it('keeps the form and loads only the list of GitHub again', () => {
        setRescuedProps(['github']);
        render(
            <RepositoryLinkForm
                projectId={1}
                repository={empty}
                github={undefined}
                canUpdate
            />,
        );

        expect(screen.getByLabelText('GitHub repository')).toBeEnabled();
        expect(
            screen.getByText(/The list of GitHub repositories did not load/),
        ).toBeInTheDocument();

        fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

        expect(router.reload).toHaveBeenCalledExactlyOnceWith(
            expect.objectContaining({ only: ['github'] }),
        );
    });
});
