import { render, screen, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Index from '@/pages/projects/Index';
import { resetInertiaMock } from '@/test/inertia-mock';

vi.mock('@inertiajs/react', async () => ({
    ...(await import('@/test/inertia-mock')),
    Deferred: ({ children }: { children: () => ReactNode }) => children(),
}));

vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

describe('projects/Index', () => {
    beforeEach(() => {
        resetInertiaMock();
    });

    it('shows a card for each project with its platform', () => {
        render(
            <Index
                projects={[
                    {
                        id: 1,
                        name: 'Api',
                        slug: 'api',
                        platform: 'laravel',
                    },
                    {
                        id: 2,
                        name: 'Shop',
                        slug: 'shop',
                        platform: 'vue',
                    },
                ]}
                stats={[]}
                can={{ create: true }}
            />,
        );

        const cards = screen.getAllByRole('listitem');
        expect(cards).toHaveLength(2);
        expect(within(cards[0]).getByText('laravel')).toBeVisible();
        expect(within(cards[1]).getByText('vue')).toBeVisible();
        expect(screen.queryByText('Legacy SDK')).toBeNull();
    });
});
