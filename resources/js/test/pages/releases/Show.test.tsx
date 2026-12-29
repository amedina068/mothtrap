import { fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { NewIssue } from '@/components/releases/NewIssues';
import Show from '@/pages/releases/Show';
import { resetInertiaMock, router } from '@/test/inertia-mock';

/** What `<Deferred>` shows. The real one is in `deferred-failures.test.tsx`. */
let deferred: 'loaded' | 'loading' | 'failed' = 'loaded';

vi.mock('@inertiajs/react', async () => ({
    ...(await import('@/test/inertia-mock')),
    Deferred: (props: {
        fallback: ReactNode;
        rescue: (state: { reloading: boolean }) => ReactNode;
        children: () => ReactNode;
    }) =>
        ({
            loaded: props.children,
            loading: () => props.fallback,
            failed: () => props.rescue({ reloading: false }),
        })[deferred](),
}));
vi.mock('@/layouts/AppLayout', () => ({
    default: ({ children }: { children: ReactNode }) => children,
}));

const meta = {
    per_page: 25,
    total: 0,
    next_cursor: null,
    prev_cursor: null,
    from: null,
    to: null,
};

const issue: NewIssue = {
    id: 41,
    short_id: 'MOTH-41',
    title: 'App\\Exceptions\\PaymentError: The card was declined',
    culprit: 'App\\Http\\Controllers\\PaymentController::store',
    level: 'error',
    status: 'unresolved',
    is_regression: false,
    regressed_at: null,
    regressed_in_release: null,
    times_seen: 1200,
    last_seen: '2026-12-28T10:00:00Z',
};

const release = {
    id: 9,
    version: '2026.12.4',
    created_at: '2026-12-20T10:00:00Z',
    released_at: null,
    commit: null,
};

const facts = {
    events: 1290,
    new_issues: 23,
    last_event: '2026-12-28T10:00:00Z',
    first_new_issues: [issue],
};

function page(props: Partial<ComponentProps<typeof Show>> = {}) {
    render(
        <Show
            project={{ id: 3, name: 'Shop' }}
            release={release}
            facts={facts}
            deploys={{ data: [], meta } as never}
            sourceMaps={{ data: [], total: 0, total_size: 0 }}
            {...props}
        />,
    );
}

function fact(name: string): HTMLElement {
    const term = screen
        .getAllByRole('term')
        .find((item) => item.textContent === name);

    return term!.nextElementSibling as HTMLElement;
}

beforeEach(() => {
    resetInertiaMock();
    deferred = 'loaded';
});

describe('release page', () => {
    it('shows the events, the new issues and the last event', () => {
        page();

        expect(fact('Events')).toHaveTextContent('1,290');
        expect(fact('New issues')).toHaveTextContent('23');
        expect(fact('Last event').querySelector('time')).toHaveAttribute(
            'datetime',
            '2026-12-28T10:00:00.000Z',
        );
    });

    it('lists the new issues with a link to each one', () => {
        page();

        const section = screen.getByRole('region', { name: 'New issues' });
        expect(
            within(section).getByRole('link', {
                name: 'The card was declined',
            }),
        ).toHaveAttribute('href', '/projects/3/issues/41');
        expect(section).toHaveTextContent('The 1 of 23 with the most events');
        expect(section).toHaveTextContent('MOTH-41');
    });

    it('opens the issue with a click on its row', () => {
        page();

        const clicked = vi.fn((event: Event) => event.preventDefault());
        screen
            .getByRole('link', { name: 'The card was declined' })
            .addEventListener('click', clicked);
        const row = screen.getByRole('row', { name: /MOTH-41/ });
        fireEvent.click(within(row).getAllByRole('cell')[1]);

        expect(clicked).toHaveBeenCalledOnce();
    });

    it('shows a regression as the issue list does', () => {
        page({
            facts: {
                ...facts,
                first_new_issues: [
                    {
                        ...issue,
                        is_regression: true,
                        regressed_at: '2026-12-28T09:00:00Z',
                        regressed_in_release: '2026.12.5',
                    },
                ],
            },
        });

        const row = screen.getByRole('row', { name: /MOTH-41/ });
        const badge = within(row).getByText('Regression');
        expect(badge).toHaveClass('bg-foreground');
        // The badge is before the level.
        expect(
            badge.compareDocumentPosition(within(row).getByText('error')),
        ).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
        expect(row).toHaveTextContent('in 2026.12.5');
        expect(within(row).queryByText('Unresolved')).toBeNull();
        expect(
            row.querySelector('[data-slot="issue-origin"]'),
        ).toHaveTextContent('PaymentError · PaymentController::store');
    });

    it('has one line for each part that the release does not have', () => {
        page({
            facts: {
                events: 0,
                new_issues: 0,
                last_event: null,
                first_new_issues: [],
            },
        });

        for (const [name, text] of [
            ['New issues', 'No issue started in this release.'],
            ['Deploys', /^No deploys yet\./],
            ['Source maps', /^No source maps yet\./],
        ] as const) {
            const section = screen.getByRole('region', { name });
            expect(within(section).getByText(text).tagName).toBe('P');
            expect(section.querySelectorAll('p')).toHaveLength(1);
        }

        expect(fact('Last event')).toHaveTextContent('No events');
    });

    it('shows the rest of the page while the numbers load', () => {
        deferred = 'loading';
        page({ facts: undefined });

        expect(screen.getByRole('status')).toHaveTextContent(
            'Loading the errors of this release',
        );
        expect(
            screen.getByRole('heading', { level: 1, name: '2026.12.4' }),
        ).toBeVisible();
        expect(screen.getByRole('region', { name: 'Deploys' })).toBeVisible();
    });

    it('loads only the numbers again after a failure', () => {
        deferred = 'failed';
        page({ facts: undefined });

        expect(screen.getByRole('alert')).toHaveTextContent(
            'The errors of this release did not load.',
        );
        fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

        expect(router.reload).toHaveBeenCalledWith({ only: ['facts'] });
        expect(screen.getByRole('region', { name: 'Deploys' })).toBeVisible();
    });
});
