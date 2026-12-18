import { render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/integrations/Index';
import { resetInertiaMock } from '@/test/inertia-mock';
import type {
    GithubAppRow,
    GithubInstallationRow,
    GithubIntegration,
    LinearIntegration,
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
        ...overrides,
    };
}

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

describe('the Integrations page', () => {
    it('gives the instance owner the form that creates the app', () => {
        render(
            <Index
                linear={null}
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
        expect(
            screen.getByRole('link', { name: 'Open the app on GitHub' }),
        ).toHaveAttribute('rel', 'noopener noreferrer');
        expect(screen.getByText('Suspended on GitHub')).toBeInTheDocument();
        expect(screen.getByText('Selected repositories')).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Remove the GitHub App' }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Remove' }),
        ).toBeInTheDocument();
    });

    it('asks the owner to create an app again when the key is unreadable', () => {
        render(
            <Index
                linear={null}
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

describe('the Linear section', () => {
    it('gives an admin the key form when Linear is not connected', () => {
        render(
            <Index
                github={github()}
                linear={null}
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
});
