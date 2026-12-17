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

    it('shows the Legacy SDK badge only on a project with legacy traffic', () => {
        render(
            <Index
                projects={[
                    {
                        id: 1,
                        name: 'Api',
                        slug: 'api',
                        platform: 'laravel',
                        legacy_sdk: false,
                    },
                    {
                        id: 2,
                        name: 'Shop',
                        slug: 'shop',
                        platform: 'vue',
                        legacy_sdk: true,
                    },
                ]}
                stats={[]}
                can={{ create: true }}
            />,
        );

        const cards = screen.getAllByRole('listitem');
        expect(cards).toHaveLength(2);
        expect(within(cards[0]).queryByText('Legacy SDK')).toBeNull();
        expect(within(cards[1]).getByText('Legacy SDK')).toBeVisible();
    });
});
