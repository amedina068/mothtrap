import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@inertiajs/react', () => ({ usePage: vi.fn() }));

// The hook keeps the last path in its module, so each test loads a fresh
// copy of the module and seeds its own first mount.
let useFocusMain: typeof import('@/hooks/use-focus-main').useFocusMain;
let usePage: typeof import('@inertiajs/react').usePage;
let MAIN_ID: string;

beforeEach(async () => {
    vi.resetModules();
    ({ useFocusMain } = await import('@/hooks/use-focus-main'));
    ({ usePage } = await import('@inertiajs/react'));
    ({ MAIN_ID } = await import('@/lib/nav'));
});

function Shell({ heading = true }: { heading?: boolean }) {
    useFocusMain();

    return (
        <>
            <button type="button">Outside</button>
            <main id={MAIN_ID} tabIndex={-1}>
                {heading && <h1>Title</h1>}
                <h2 id="details">Details</h2>
                <input id="limit" aria-label="Limit" />
            </main>
        </>
    );
}

function at(url: string) {
    vi.mocked(usePage).mockReturnValue({ url } as ReturnType<typeof usePage>);
}

describe('useFocusMain', () => {
    it('keeps the focus on the first page load', () => {
        at('/projects');
        render(<Shell />);

        expect(document.body).toHaveFocus();
    });

    it('moves the focus to the h1 when the path changes', () => {
        at('/projects');
        const { rerender } = render(<Shell />);

        at('/members');
        rerender(<Shell />);

        expect(screen.getByRole('heading', { level: 1 })).toHaveFocus();
    });

    it('moves the focus to the section of the link', () => {
        at('/projects');
        const { rerender } = render(<Shell />);

        at('/members#details');
        rerender(<Shell />);

        expect(screen.getByRole('heading', { level: 2 })).toHaveFocus();
    });

    it('moves the focus to the field of the link, which stays in the Tab order', () => {
        at('/projects');
        const { rerender } = render(<Shell />);

        at('/members#limit');
        rerender(<Shell />);

        expect(screen.getByLabelText('Limit')).toHaveFocus();
        expect(screen.getByLabelText('Limit')).not.toHaveAttribute('tabindex');
    });

    it('moves the focus to the h1 when the page has no such section', () => {
        at('/projects');
        const { rerender } = render(<Shell />);

        at('/members#other');
        rerender(<Shell />);

        expect(screen.getByRole('heading', { level: 1 })).toHaveFocus();
    });

    it('keeps the focus when only the query changes', () => {
        at('/members');
        const { rerender } = render(<Shell />);
        screen.getByRole('button', { name: 'Outside' }).focus();

        at('/members?page=2');
        rerender(<Shell />);

        expect(screen.getByRole('button', { name: 'Outside' })).toHaveFocus();
    });

    it('moves the focus when the next page mounts its own layout', () => {
        at('/members');
        const { unmount } = render(<Shell />);
        unmount();

        at('/settings/profile');
        render(<Shell />);

        expect(screen.getByRole('heading', { level: 1 })).toHaveFocus();
    });

    it('moves the focus to the main landmark when the page has no h1', () => {
        at('/projects');
        const { rerender } = render(<Shell heading={false} />);

        at('/channels');
        rerender(<Shell heading={false} />);

        expect(screen.getByRole('main')).toHaveFocus();
    });
});
