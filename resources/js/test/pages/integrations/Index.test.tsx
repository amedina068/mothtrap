import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactElement, ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/integrations/Index';
import {
    resetInertiaMock,
    setFormPage,
    setPageFlash,
    submitted,
} from '@/test/inertia-mock';
import type {
    GithubAppRow,
    GithubInstallationRow,
    GithubIntegration,
    JiraIntegration,
    LinearIntegration,
    ShortcutIntegration,
} from '@/types/integrations';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

const app: GithubAppRow = {
    id: 1,
    web_url: 'https://github.com',
    host: 'github.com',
    slug: 'mothtrap-errors',
    html_url: 'https://github.com/apps/mothtrap-errors',
    owner_login: 'acme',
    owner_type: 'Organization',
    is_enterprise: false,
    webhook_active: false,
    last_webhook_at: null,
    readable: true,
};

const installation: GithubInstallationRow = {
    id: 3,
    app_id: 1,
    account_login: 'acme',
    account_type: 'Organization',
    repository_selection: 'selected',
    state: 'suspended',
    settings_url:
        'https://github.com/organizations/acme/settings/installations/777',
};

function github(overrides: Partial<GithubIntegration> = {}): GithubIntegration {
    return {
        apps: [],
        installations: [],
        reachable: true,
        default_name: 'Mothtrap errors.example.com',
        return_url: window.location.origin,
        projects: { total: 2, linked: 0, next: { id: 7, name: 'Storefront' } },
        ...overrides,
    };
}

const shortcut: ShortcutIntegration = {
    workspace: 'Acme Stories',
    member_name: 'Ana Ruiz',
    token_last4: '9876',
    default_team_id: null,
    teams: [
        { id: 'team-pay', name: 'Payments' },
        { id: 'team-web', name: 'Web' },
    ],
    last_error: null,
    connected_at: '2026-12-29T10:00:00Z',
};

const jira: JiraIntegration = {
    site: 'acme.atlassian.net',
    member_name: 'Ana Ruiz',
    token_last4: 'wxyz',
    project_id: '10001',
    projects: [
        { id: '10000', key: 'OPS', name: 'Operations' },
        { id: '10001', key: 'SHOP', name: 'Shop' },
    ],
    issue_type_id: '2',
    issue_types: [
        { id: '1', name: 'Task' },
        { id: '2', name: 'Bug' },
    ],
    last_error: null,
    connected_at: '2026-12-29T10:00:00Z',
};

const linear: LinearIntegration = {
    workspace: 'Acme Inc',
    url_key: 'acme',
    viewer_name: 'Ana Ruiz',
    key_last4: 'wxyz',
    default_team_id: 'team-eng',
    teams: [
        { id: 'team-eng', key: 'ENG', name: 'Engineering' },
        { id: 'team-ops', key: 'OPS', name: 'Operations' },
    ],
    last_error: null,
    connected_at: '2026-12-18T10:00:00Z',
};

beforeAll(() => {
    globalThis.ResizeObserver ??= class {
        observe() {}
        unobserve() {}
        disconnect() {}
    };
});

beforeEach(() => {
    resetInertiaMock();
});

/** The state of each step of the GitHub setup, in order. */
function steps(): string[] {
    return screen
        .getAllByText(/^(Done|Next step|Not started)$/)
        .map((badge) => badge.textContent ?? '');
}

describe('the Integrations page', () => {
    it('gives the instance owner the form that creates the app', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github()}
                can={{ create_app: true, connect: true }}
            />,
        );

        expect(
            screen.getByRole('button', { name: 'Create the GitHub App' }),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('App name')).toHaveValue(
            'Mothtrap errors.example.com',
        );
        expect(
            screen.getByLabelText('GitHub Enterprise Server host (optional)'),
        ).toBeInTheDocument();
    });

    it('tells an admin who is not the owner to ask the owner', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github()}
                can={{ create_app: false, connect: true }}
            />,
        );

        expect(
            screen.getByText(
                'Ask the instance owner to create the GitHub App.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Create the GitHub App' }),
        ).not.toBeInTheDocument();
    });

    it('warns when GitHub cannot reach the instance', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github({ reachable: false })}
                can={{ create_app: true, connect: true }}
            />,
        );

        expect(
            screen.getByText('GitHub cannot reach this instance.'),
        ).toBeInTheDocument();
        expect(
            screen.getByText(/Resolve by commit uses deploys only/),
        ).toBeInTheDocument();
    });

    it('shows the app, the connect link and the installations', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github({ apps: [app], installations: [installation] })}
                can={{ create_app: false, connect: true }}
            />,
        );

        expect(
            screen.getByRole('link', { name: 'Connect GitHub' }),
        ).toHaveAttribute(
            'href',
            '/integrations/github/installations/create?app=1',
        );
        expect(steps()).toEqual(['Done', 'Next step', 'Not started']);
        expect(
            screen.getByRole('link', { name: 'Open the app on GitHub' }),
        ).toHaveAttribute('rel', 'noopener noreferrer');
        expect(screen.getByText('Suspended on GitHub')).toBeInTheDocument();
        expect(screen.getByText('Selected repositories')).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Remove the GitHub App' }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByRole('button', {
                name: 'Remove the installation of acme',
            }),
        ).toBeInTheDocument();
    });

    it('asks the owner to create an app again when the key is unreadable', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github({ apps: [{ ...app, readable: false }] })}
                can={{ create_app: true, connect: true }}
            />,
        );

        expect(
            screen.getByText(
                'Mothtrap cannot read the credentials of this GitHub App.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('link', { name: 'Connect GitHub' }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Create the GitHub App' }),
        ).toBeInTheDocument();
    });

    it('gives a member no action', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github({ apps: [app] })}
                can={{ create_app: false, connect: false }}
            />,
        );

        expect(
            screen.getByText(
                'No installation yet. Ask an admin of the organization to connect GitHub.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('link', { name: 'Connect GitHub' }),
        ).toBeNull();
    });
});

const noProject: Partial<GithubIntegration> = {
    apps: [app],
    installations: [{ ...installation, state: 'active' }],
    projects: { total: 0, linked: 0, next: null },
};

function showGithub(
    overrides: Partial<GithubIntegration>,
    connect = true,
): ReturnType<typeof render> {
    return render(
        <Index
            linear={null}
            shortcut={null}
            jira={null}
            github={github(overrides)}
            can={{ create_app: false, connect }}
        />,
    );
}

describe('the steps of the GitHub setup', () => {
    it('starts with the app', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github()}
                can={{ create_app: true, connect: true }}
            />,
        );

        expect(steps()).toEqual(['Next step', 'Not started', 'Not started']);
        expect(
            screen.queryByRole('link', { name: /Pick the repository/ }),
        ).toBeNull();
    });

    it('sends an admin to the first project with no repository', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github({
                    apps: [app],
                    installations: [{ ...installation, state: 'active' }],
                })}
                can={{ create_app: false, connect: true }}
            />,
        );

        expect(steps()).toEqual(['Done', 'Done', 'Next step']);
        expect(
            screen.getByText(/0 of 2 projects have a repository/),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', {
                name: 'Pick the repository of Storefront',
            }),
        ).toHaveAttribute('href', '/projects/7/settings#repository-heading');
    });

    it('is done when a project has a repository', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github({
                    apps: [app],
                    installations: [{ ...installation, state: 'active' }],
                    projects: { total: 1, linked: 1, next: null },
                })}
                can={{ create_app: false, connect: true }}
            />,
        );

        expect(steps()).toEqual(['Done', 'Done', 'Done']);
        expect(
            screen.getByText(/1 of 1 project has a repository/),
        ).toBeInTheDocument();
    });

    it('says what to do when GitHub shows no Install button', () => {
        showGithub({ apps: [app] });

        expect(
            screen.getByText(/If GitHub shows no Install button/),
        ).toBeInTheDocument();
    });

    it('sends an admin to GitHub for a suspended installation', () => {
        showGithub({ apps: [app], installations: [installation] });

        expect(steps()).toEqual(['Done', 'Next step', 'Not started']);
        expect(
            screen.getByText(
                'GitHub suspended the installation. Open it on GitHub with the link in the list, then unsuspend it.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Connect GitHub' }),
        ).toHaveAttribute('data-variant', 'outline');
        expect(screen.queryByText(/no Install button/)).toBeNull();
    });

    it('asks an admin to install a removed app again', () => {
        showGithub({
            apps: [app],
            installations: [{ ...installation, state: 'removed' }],
        });

        expect(
            screen.getByText(
                'The app was removed from GitHub. Select Connect GitHub to install it again. Then pick the repository of each project again.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Connect GitHub' }),
        ).toHaveAttribute('data-variant', 'default');
    });

    it.each(['suspended', 'removed'] as const)(
        'sends a member to an admin for a %s installation',
        (state) => {
            showGithub(
                {
                    apps: [app],
                    installations: [{ ...installation, state }],
                },
                false,
            );

            expect(
                screen.getByText(
                    'No installation is active. Ask an admin of the organization to connect GitHub again.',
                ),
            ).toBeInTheDocument();
            expect(
                screen.queryByRole('link', { name: 'Connect GitHub' }),
            ).toBeNull();
        },
    );

    it('sends an admin with no project to the new project page', () => {
        showGithub(noProject);

        expect(
            screen.getByText(
                'This organization has no project yet. Create a project, then pick its repository.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Create a project' }),
        ).toHaveAttribute('href', '/projects/create');
        expect(screen.queryByText(/0 of 0/)).toBeNull();
    });

    it('sends a member with no project to an admin', () => {
        showGithub(noProject, false);

        expect(
            screen.getByText(
                'This organization has no project yet. Ask an admin of the organization to create one.',
            ),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('link', { name: 'Create a project' }),
        ).toBeNull();
    });

    it('says how to turn the webhook on, before and after the app exists', () => {
        const { unmount } = showGithub({ reachable: false });
        expect(screen.getByRole('status')).toHaveTextContent(
            'restart Mothtrap before you create the app.',
        );
        unmount();

        showGithub({ reachable: false, apps: [app] });
        expect(screen.getByRole('status')).toHaveTextContent(
            'To get the webhook, set APP_URL to a public https address and restart Mothtrap. Then open the settings of the app on GitHub. Set the callback URL to APP_URL/integrations/github/setup and the webhook URL to APP_URL/api/integrations/github/webhook. Select Active.',
        );
    });

    it('shows why a step on GitHub did not finish', () => {
        setPageFlash({
            github_notice: {
                variant: 'destructive',
                title: 'The setup of the GitHub App expired.',
                detail: 'Start again.',
            },
        });
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github()}
                can={{ create_app: true, connect: true }}
            />,
        );

        expect(screen.getByRole('alert')).toHaveTextContent(
            'The setup of the GitHub App expired.Start again.',
        );
    });

    it('warns when APP_URL is not the address of the browser', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github({ return_url: 'https://errors.example.com' })}
                can={{ create_app: true, connect: true }}
            />,
        );

        expect(
            screen.getByRole('link', {
                name: 'the Integrations page on that address',
            }),
        ).toHaveAttribute('href', 'https://errors.example.com/integrations');
    });
});

describe('the Linear section', () => {
    it('gives an admin the key form when Linear is not connected', () => {
        render(
            <Index
                github={github()}
                linear={null}
                shortcut={null}
                jira={null}
                can={{ create_app: false, connect: true }}
            />,
        );

        expect(screen.getByLabelText('Linear API key')).toHaveAttribute(
            'type',
            'password',
        );
        expect(
            screen.getByRole('button', { name: 'Connect Linear' }),
        ).toBeInTheDocument();
        expect(
            screen.getByText(/Linear shows the person who made the key/),
        ).toBeInTheDocument();
    });

    it('tells a member to ask an admin', () => {
        render(
            <Index
                github={github()}
                linear={null}
                shortcut={null}
                jira={null}
                can={{ create_app: false, connect: false }}
            />,
        );

        expect(
            screen.getByText(
                'Ask an admin of the organization to connect Linear.',
            ),
        ).toBeInTheDocument();
        expect(screen.queryByLabelText('Linear API key')).toBeNull();
    });

    it('shows the workspace, the last 4 characters and the team picker to an admin', () => {
        render(
            <Index
                github={github()}
                linear={linear}
                shortcut={null}
                jira={null}
                can={{ create_app: false, connect: true }}
            />,
        );

        expect(screen.getByText('Acme Inc')).toBeInTheDocument();
        expect(screen.getByText('wxyz')).toBeInTheDocument();
        expect(screen.getByText(/Ana Ruiz as the author/)).toBeInTheDocument();
        expect(screen.getByLabelText('Team of new tickets')).toHaveValue(
            'team-eng',
        );
        expect(
            screen.getByLabelText('New Linear API key (optional)'),
        ).toHaveValue('');
        expect(
            screen.getByRole('button', { name: 'Save Linear settings' }),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Remove Linear' }),
        ).toBeInTheDocument();
    });

    it('shows the state to a member with no form', () => {
        render(
            <Index
                github={github()}
                linear={linear}
                shortcut={null}
                jira={null}
                can={{ create_app: false, connect: false }}
            />,
        );

        expect(
            screen.getByText('New tickets go to Engineering (ENG).'),
        ).toBeInTheDocument();
        expect(screen.queryByLabelText('Team of new tickets')).toBeNull();
        expect(
            screen.queryByRole('button', { name: 'Remove Linear' }),
        ).toBeNull();
    });

    it('asks an admin to reconnect after Linear refused the key', () => {
        render(
            <Index
                github={github()}
                linear={{
                    ...linear,
                    last_error: 'Linear refused the key (401).',
                }}
                shortcut={null}
                jira={null}
                can={{ create_app: false, connect: true }}
            />,
        );

        expect(screen.getByText('Reconnect Linear')).toBeInTheDocument();
        expect(
            screen.getByText(
                'Linear refused the key (401). Paste a new key, then save.',
            ),
        ).toBeInTheDocument();
    });

    it('links to the page that connects an AI agent', () => {
        render(
            <Index
                linear={null}
                shortcut={null}
                jira={null}
                github={github()}
                can={{ create_app: false, connect: false }}
            />,
        );

        expect(
            screen.getByRole('link', { name: 'AI agents (MCP)' }),
        ).toHaveAttribute('href', '/settings/agents');
    });
});

describe('the Shortcut section', () => {
    const page = (
        value: ShortcutIntegration | null,
        connect: boolean,
    ): ReactElement => (
        <Index
            github={github()}
            linear={null}
            shortcut={value}
            jira={null}
            can={{ create_app: false, connect }}
        />
    );

    it('gives an admin the token form when Shortcut is not connected', () => {
        render(page(null, true));

        expect(screen.getByLabelText('Shortcut API token')).toHaveAttribute(
            'type',
            'password',
        );
        expect(
            screen.getByRole('button', { name: 'Connect Shortcut' }),
        ).toBeInTheDocument();
    });

    it('shows an admin the workspace and the team picker', () => {
        render(page(shortcut, true));

        expect(screen.getByText('Acme Stories')).toBeInTheDocument();
        expect(screen.getByText('9876')).toBeInTheDocument();
        expect(
            screen.getByText(/Ana Ruiz as the requester/),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('Team of new stories')).toHaveDisplayValue(
            'No team',
        );
        expect(
            screen.getByRole('button', { name: 'Remove Shortcut' }),
        ).toBeInTheDocument();
    });

    it('shows a member the state with no form', () => {
        render(page({ ...shortcut, default_team_id: 'team-pay' }, false));

        expect(
            screen.getByText('New stories go to Payments.'),
        ).toBeInTheDocument();
        expect(screen.queryByLabelText('Team of new stories')).toBeNull();
        expect(
            screen.queryByRole('button', { name: 'Remove Shortcut' }),
        ).toBeNull();
    });

    it('asks an admin for a new token after Shortcut refused it', () => {
        render(
            page(
                {
                    ...shortcut,
                    last_error: 'Shortcut refused the token (401).',
                },
                true,
            ),
        );

        expect(
            screen.getByText(
                'Shortcut refused the token (401). Paste a new token, then save.',
            ),
        ).toBeInTheDocument();
    });
});

describe('the Jira section', () => {
    const page = (value: JiraIntegration | null, connect: boolean) => (
        <Index
            linear={null}
            shortcut={null}
            jira={value}
            github={github()}
            can={{ create_app: false, connect }}
        />
    );

    it('gives an admin the form of the site when Jira is not connected', () => {
        render(page(null, true));

        expect(screen.getByLabelText('Jira site')).toBeInTheDocument();
        expect(screen.getByLabelText('Atlassian account email')).toHaveValue(
            '',
        );
        expect(screen.getByLabelText('Atlassian API token')).toHaveAttribute(
            'type',
            'password',
        );
        expect(
            screen.getByRole('button', { name: 'Connect Jira' }),
        ).toBeInTheDocument();
    });

    it('asks for a project when the account has more than one', () => {
        render(
            page(
                {
                    ...jira,
                    project_id: null,
                    issue_type_id: null,
                    issue_types: [],
                },
                true,
            ),
        );

        expect(
            screen.getByText(/Pick a project to create Jira issues\./),
        ).toBeInTheDocument();
        expect(screen.getByLabelText('Project of new issues')).toHaveValue('');
        expect(
            screen.queryByLabelText('Type of new issues'),
        ).not.toBeInTheDocument();
    });

    it('hides the types of the old project after the project changes', () => {
        render(page(jira, true));

        expect(screen.getByLabelText('Type of new issues')).toHaveValue('2');

        fireEvent.change(screen.getByLabelText('Project of new issues'), {
            target: { value: '10000' },
        });

        expect(
            screen.queryByLabelText('Type of new issues'),
        ).not.toBeInTheDocument();

        fireEvent.change(screen.getByLabelText('Project of new issues'), {
            target: { value: '10001' },
        });

        expect(screen.getByLabelText('Type of new issues')).toHaveValue('2');
    });

    it('shows the type that Mothtrap picked after a save of a new project', () => {
        const saved: JiraIntegration = {
            ...jira,
            project_id: '10000',
            issue_type_id: '7',
            issue_types: [{ id: '7', name: 'Incident' }],
        };
        const { rerender } = render(page(jira, true));
        setFormPage({ props: { jira: saved } });

        fireEvent.change(screen.getByLabelText('Project of new issues'), {
            target: { value: '10000' },
        });
        fireEvent.click(
            screen.getByRole('button', { name: 'Save Jira settings' }),
        );
        rerender(page(saved, true));

        expect(submitted).toEqual([
            { api_token: '', project_id: '10000', issue_type_id: '' },
        ]);
        expect(screen.getByLabelText('Type of new issues')).toHaveValue('7');
    });

    it('shows a member where the issues go, with no form', () => {
        render(page(jira, false));

        expect(
            screen.getByText(/New issues go to Shop \(SHOP\) as Bug\./),
        ).toBeInTheDocument();
        expect(
            screen.queryByLabelText('Project of new issues'),
        ).not.toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Remove Jira' }),
        ).not.toBeInTheDocument();
    });
});
