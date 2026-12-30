import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { SourceMaps } from '@/components/releases/SourceMapTable';
import Index from '@/pages/releases/Index';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));
vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: React.ReactNode }) => children,
}));

const releases = {
    data: [],
    links: { first: null, last: null, prev: null, next: null },
    meta: {
        path: '',
        per_page: 25,
        next_cursor: null,
        prev_cursor: null,
    },
};

function page(sourceMaps: SourceMaps) {
    render(
        <Index
            project={{ id: 3, name: 'Shop' } as never}
            releases={releases as never}
            sourceMaps={sourceMaps}
        />,
    );
}

const map = {
    id: 1,
    name: '~/build/assets/app-3f9c2a1b.js.map',
    source_file: '~/build/assets/app-3f9c2a1b.js',
    debug_id: '4243120c-7acc-5cbc-86b7-c8a07c9c045b',
    size: 2048,
    created_at: '2026-12-26T10:00:00Z',
    updated_at: '2026-12-26T10:00:00Z',
    last_used_at: null,
};

describe('a row of the list', () => {
    it('opens the release with a click on an empty part', () => {
        const row = {
            id: 9,
            version: '2026.12.4',
            created_at: null,
            first_event: null,
            last_event: '2026-12-28T10:00:00Z',
            events: 91,
            new_issues: 3,
            last_deploy: null,
        };
        render(
            <Index
                project={{ id: 3, name: 'Shop' } as never}
                releases={{ ...releases, data: [row] } as never}
                sourceMaps={{ data: [], total: 0, total_size: 0 }}
            />,
        );
        const clicked = vi.fn((event: Event) => event.preventDefault());
        screen
            .getByRole('link', { name: '2026.12.4' })
            .addEventListener('click', clicked);

        fireEvent.click(screen.getByRole('cell', { name: '91' }));

        expect(clicked).toHaveBeenCalledOnce();
    });
});

describe('the source maps with no release', () => {
    it('shows the maps with the count of all of them', () => {
        page({ data: [map], total: 30, total_size: 4096 });

        const section = screen.getByRole('region', {
            name: 'Source maps with no release',
        });
        expect(section).toHaveTextContent('30 files, 4.0 KB');
        expect(within(section).getByText(map.name)).toBeInTheDocument();
        expect(within(section).getByText(map.debug_id)).toBeInTheDocument();
        expect(section).toHaveTextContent(
            'The page shows the newest 1 files. The REST API lists all 30.',
        );
    });

    it('separates the thousands of the counts', () => {
        page({ data: [map], total: 1240, total_size: 4096 });

        const section = screen.getByRole('region', {
            name: 'Source maps with no release',
        });
        expect(section).toHaveTextContent('1,240 files, 4.0 KB');
        expect(section).toHaveTextContent('The REST API lists all 1,240.');
    });

    it('says nothing in a project with no such map', () => {
        page({ data: [], total: 0, total_size: 0 });

        expect(screen.queryByText(/^Source maps/)).not.toBeInTheDocument();
        expect(screen.getByText('No releases yet.')).toBeInTheDocument();
    });
});
