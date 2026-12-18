import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { RepositoryLinkForm } from '@/components/projects/settings/RepositoryLinkForm';
import { resetInertiaMock, submitted } from '@/test/inertia-mock';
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
