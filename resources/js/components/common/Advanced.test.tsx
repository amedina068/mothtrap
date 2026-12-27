import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { Advanced } from '@/components/common/Advanced';

let url = '/projects/1/settings';

vi.mock('@inertiajs/react', () => ({ usePage: () => ({ url }) }));

beforeEach(() => {
    url = '/projects/1/settings';
});

function part(hasError = false) {
    return (
        <Advanced
            id="advanced-heading"
            summary="Events stay 90 days."
            hasError={hasError}
        >
            <input id="retention" aria-label="Event retention" />
        </Advanced>
    );
}

describe('Advanced', () => {
    it('is closed, and shows the present values', () => {
        render(part());

        expect(
            screen.getByRole('heading', { level: 2, name: 'Advanced' }),
        ).toBeVisible();
        expect(screen.getByText('Events stay 90 days.')).toBeVisible();
        expect(screen.getByLabelText('Event retention')).not.toBeVisible();
    });

    it('opens when a field inside has an error', () => {
        const { rerender } = render(part());
        rerender(part(true));

        expect(screen.getByLabelText('Event retention')).toBeVisible();
    });

    it('opens for a link to a field inside, and not for another link', () => {
        url = '/projects/1/settings#repository-heading';
        const { unmount } = render(part());
        expect(screen.getByLabelText('Event retention')).not.toBeVisible();
        unmount();

        url = '/projects/1/settings#retention';
        render(part());
        expect(screen.getByLabelText('Event retention')).toBeVisible();
    });
});
