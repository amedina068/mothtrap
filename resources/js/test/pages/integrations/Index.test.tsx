import { render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/integrations/Index';
import { resetInertiaMock } from '@/test/inertia-mock';
import type {
    GithubAppRow,
    GithubInstallationRow,
    GithubIntegration,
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
