import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { LegacySdkNotice } from '@/components/projects/LegacySdkNotice';
import { resetInertiaMock, setPageProps, visits } from '@/test/inertia-mock';
import type { LegacyNotice } from '@/types/projects';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const notice: LegacyNotice = {
    project_id: 4,
    protocols: [
        {
            protocol: 'rollbar',
            label: 'Rollbar',
            last_used_at: '2026-12-15T10:00:00Z',
        },
        {
            protocol: 'sentry',
            label: 'Sentry',
            last_used_at: '2026-12-16T09:30:00Z',
        },
    ],
    migrate_url: 'https://errors.example.com/docs/migrate',
};

describe('LegacySdkNotice', () => {
    beforeEach(() => {
        resetInertiaMock();
    });

    it('shows nothing with no notice', () => {
        setPageProps({ legacy_notice: null });
        const { container } = render(<LegacySdkNotice />);

        expect(container).toBeEmptyDOMElement();
    });

    it('shows nothing outside of a project page', () => {
        setPageProps({});
        const { container } = render(<LegacySdkNotice />);

        expect(container).toBeEmptyDOMElement();
    });

    it('names each protocol, its last use and the migration guide', () => {
        setPageProps({ legacy_notice: notice });
        render(<LegacySdkNotice />);

        const banner = screen.getByRole('status');
        expect(banner).toHaveTextContent(
            'This project still sends Rollbar and Sentry payloads.',
        );
        expect(banner).toHaveTextContent('v1.0.0 removes them.');
        expect(banner).toHaveTextContent('Last Rollbar payload:');
        expect(banner).toHaveTextContent('Last Sentry payload:');
        expect(
            screen.getByRole('link', { name: 'Read the migration guide' }),
        ).toHaveAttribute('href', 'https://errors.example.com/docs/migrate');
    });

    it('hides the notice for 7 days with one request', () => {
        setPageProps({
            legacy_notice: { ...notice, protocols: [notice.protocols[1]] },
        });
        render(<LegacySdkNotice />);

        expect(screen.getByRole('status')).toHaveTextContent(
            'This project still sends Sentry payloads.',
        );
        fireEvent.click(
            screen.getByRole('button', { name: 'Hide notice for 7 days' }),
        );

        expect(visits).toHaveLength(1);
        expect(visits[0].url).toBe('/projects/4/legacy-notice');
        expect(visits[0].method).toBe('delete');
    });
});
