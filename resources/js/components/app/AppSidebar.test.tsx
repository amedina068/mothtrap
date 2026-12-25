import { usePage } from '@inertiajs/react';
import { render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import AppSidebar from '@/components/app/AppSidebar';
import { SidebarProvider } from '@/components/ui/sidebar';
import { rememberProject } from '@/lib/nav';
import type { Workspace } from '@/types/projects';

vi.mock('@inertiajs/react', () => ({
    usePage: vi.fn(),
    router: { flushAll: vi.fn() },
    Link: ({
        href,
        children,
        onClick,
    }: {
        href: string | { url: string };
        children: ReactNode;
        onClick?: () => void;
    }) => (
        <a href={typeof href === 'string' ? href : href.url} onClick={onClick}>
            {children}
        </a>
    ),
}));

const alpha = { id: 1, name: 'Alpha', platform: null, has_issues: false };
const beta = { id: 2, name: 'Beta', platform: null, has_issues: false };

function showPage(url: string, project: Workspace['project']) {
    const workspace: Workspace = {
        organization: { id: 1, name: 'Example', role: 'owner' },
        projects: [alpha, beta],
        project,
    };

    vi.mocked(usePage).mockReturnValue({
        url,
        props: {
            auth: { user: { name: 'Ana', email: 'ana@example.com' } },
            workspace,
        },
    } as unknown as ReturnType<typeof usePage>);
}

function sidebar() {
    return (
        <SidebarProvider>
            <AppSidebar />
        </SidebarProvider>
    );
}

describe('AppSidebar', () => {
    beforeEach(() => {
        window.localStorage.clear();
        window.matchMedia = vi.fn().mockReturnValue({
            matches: false,
            addEventListener: vi.fn(),
            removeEventListener: vi.fn(),
        });
    });

    it('keeps the project of the last project page on a page with no project', () => {
        rememberProject(alpha.id);
        showPage('/projects/2/issues', beta);
        const { rerender } = render(sidebar());

        showPage('/projects', null);
        rerender(sidebar());

        expect(screen.getByRole('link', { name: 'Issues' })).toHaveAttribute(
            'href',
            '/projects/2/issues',
        );
        expect(window.localStorage.getItem('mothtrap:last-project')).toBe('2');
    });
});
