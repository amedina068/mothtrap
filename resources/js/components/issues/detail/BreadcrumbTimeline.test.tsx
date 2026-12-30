import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import {
    BREADCRUMB_LIMIT,
    BreadcrumbTimeline,
} from '@/components/issues/detail/BreadcrumbTimeline';
import type { Breadcrumb } from '@/types/issues';

function crumb(overrides: Partial<Breadcrumb>): Breadcrumb {
    return {
        timestamp: '2026-12-11T10:00:00Z',
        type: 'default',
        category: null,
        message: null,
        level: 'info',
        data: null,
        ...overrides,
    };
}

describe('BreadcrumbTimeline', () => {
    it('gives a critical crumb the dot of an error', () => {
        const { container } = render(
            <BreadcrumbTimeline
                breadcrumbs={[
                    crumb({ level: 'critical', message: 'Disk is full' }),
                ]}
            />,
        );

        expect(container.querySelector('.bg-destructive')).not.toBeNull();
    });

    it('renders 3 crumbs in order as an ordered list', () => {
        render(
            <BreadcrumbTimeline
                breadcrumbs={[
                    crumb({ category: 'queue.job', message: 'Processing' }),
                    crumb({
                        category: 'http',
                        data: {
                            method: 'POST',
                            url: 'https://api.example.com/charge',
                            status_code: 502,
                        },
                    }),
                    crumb({
                        category: 'log',
                        level: 'error',
                        message: 'Charge failed',
                    }),
                ]}
            />,
        );

        expect(
            screen.getByRole('heading', { name: 'Breadcrumbs (3)' }),
        ).toBeInTheDocument();
        const items = within(screen.getByRole('list')).getAllByRole('listitem');
        expect(items).toHaveLength(3);
        expect(items[0]).toHaveTextContent('queue.job');
        expect(items[0]).toHaveTextContent('Processing');
        expect(items[1]).toHaveTextContent(
            'POST https://api.example.com/charge [502]',
        );
        expect(
            within(items[1]).getByRole('link', {
                name: 'https://api.example.com/charge',
            }),
        ).toHaveAttribute('rel', 'noopener noreferrer');
        expect(items[2]).toHaveTextContent('error');
    });

    it('shows a javascript URL in a crumb as text', () => {
        render(
            <BreadcrumbTimeline
                breadcrumbs={[crumb({ data: { url: 'javascript:alert(1)' } })]}
            />,
        );

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
        expect(screen.getByText('javascript:alert(1)')).toBeInTheDocument();
    });

    it('shows the newest crumbs and a button for the older ones', () => {
        const crumbs = Array.from({ length: BREADCRUMB_LIMIT + 3 }, (_, n) =>
            crumb({ message: `Step ${n + 1}` }),
        );

        render(<BreadcrumbTimeline breadcrumbs={crumbs} />);

        expect(screen.queryByText('Step 1')).not.toBeInTheDocument();
        expect(screen.getByText('Step 15')).toBeInTheDocument();

        fireEvent.click(screen.getByRole('button', { name: 'Show all 15' }));

        expect(screen.getByText('Step 1')).toBeInTheDocument();
    });

    it('does not show for an event with no breadcrumbs', () => {
        const { container } = render(<BreadcrumbTimeline breadcrumbs={[]} />);

        expect(container).toBeEmptyDOMElement();
    });
});
