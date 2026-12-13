import { usePage } from '@inertiajs/react';
import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { MAIN_ID, useFocusMain } from '@/hooks/useFocusMain';

vi.mock('@inertiajs/react', () => ({ usePage: vi.fn() }));

function Shell({ heading = true }: { heading?: boolean }) {
    useFocusMain();

    return (
        <>
            <button type="button">Outside</button>
            <main id={MAIN_ID} tabIndex={-1}>
                {heading && <h1>Title</h1>}
            </main>
        </>
    );
}

function at(url: string) {
    vi.mocked(usePage).mockReturnValue({ url } as ReturnType<typeof usePage>);
}

describe('useFocusMain', () => {
    beforeEach(() => {
        vi.mocked(usePage).mockReset();
    });

    // The hook keeps the last path between mounts, so the steps run in order.
    it('moves the focus to the h1 only when the path changes', () => {
        at('/projects');
        const { rerender, unmount } = render(<Shell />);
        expect(document.body).toHaveFocus();

        at('/members');
        rerender(<Shell />);
        expect(screen.getByRole('heading', { level: 1 })).toHaveFocus();

        screen.getByRole('button', { name: 'Outside' }).focus();
        at('/members?page=2');
        rerender(<Shell />);
        expect(screen.getByRole('button', { name: 'Outside' })).toHaveFocus();

        // Each page mounts its own layout.
        unmount();
        at('/settings/profile');
        render(<Shell />);
        expect(screen.getByRole('heading', { level: 1 })).toHaveFocus();
    });

    it('moves the focus to the main landmark when the page has no h1', () => {
        at('/channels');
        render(<Shell heading={false} />);

        expect(screen.getByRole('main')).toHaveFocus();
    });
});
