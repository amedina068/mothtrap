import { usePage } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import AppLayout from '@/layouts/AppLayout';

vi.mock('@inertiajs/react', () => ({
    usePage: vi.fn(),
    router: { flushAll: vi.fn() },
    Link: ({
        href,
        children,
        ...rest
    }: Omit<ComponentProps<'a'>, 'href'> & {
        href: string | { url: string };
    }) => (
        <a href={typeof href === 'string' ? href : href.url} {...rest}>
            {children}
        </a>
    ),
}));

function at(url: string) {
    vi.mocked(usePage).mockReturnValue({
        url,
        props: {
            auth: { user: { name: 'Ana', email: 'ana@example.com' } },
            sidebarOpen: true,
            workspace: null,
        },
    } as unknown as ReturnType<typeof usePage>);
}

describe('AppLayout', () => {
    beforeEach(() => {
        window.matchMedia = vi.fn().mockReturnValue({
            matches: false,
            addEventListener: vi.fn(),
            removeEventListener: vi.fn(),
        });
    });

    it('shows the breadcrumbs in the header, the last one as the current page', () => {
        at('/projects/2/issues');
        render(
            <AppLayout
                breadcrumbs={[
                    { title: 'Storefront', href: '/projects/2/issues' },
                    { title: 'Issues', href: '/projects/2/issues' },
                ]}
            >
                <h1>Issues</h1>
            </AppLayout>,
        );

        const trail = within(screen.getByRole('banner')).getByRole(
            'navigation',
            { name: 'Breadcrumb' },
        );
        expect(
            within(trail).getByRole('link', { name: 'Storefront' }),
        ).toHaveAttribute('href', '/projects/2/issues');
        expect(within(trail).getByText('Issues')).toHaveAttribute(
            'aria-current',
            'page',
        );
    });

    it('shows no breadcrumb trail when the page gives none', () => {
        at('/projects');
        render(
            <AppLayout>
                <h1>Projects</h1>
            </AppLayout>,
        );

        expect(
            screen.queryByRole('navigation', { name: 'Breadcrumb' }),
        ).not.toBeInTheDocument();
    });
});
