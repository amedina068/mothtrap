import { router } from '@inertiajs/react';
import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { useBackCloses } from '@/hooks/use-back-closes';

vi.mock('@inertiajs/react', () => ({ router: { reload: vi.fn() } }));

const page = { page: { component: 'alerts/Index', props: { rules: [] } } };

function popState(): void {
    act(() => {
        window.dispatchEvent(new PopStateEvent('popstate', { state: null }));
    });
}

function renderDialog(onBack = vi.fn()) {
    const view = renderHook(({ open }) => useBackCloses(open, onBack), {
        initialProps: { open: true },
    });

    return { ...view, onBack };
}

beforeEach(() => {
    window.history.replaceState(page, '', '/projects/3/alerts');
    // jsdom has no scrollTo.
    window.scrollTo = vi.fn();
    vi.useFakeTimers();
    // Back lands on the entry below, which has a null state.
    vi.spyOn(window.history, 'back').mockImplementation(() => {
        window.history.replaceState(null, '');
        window.dispatchEvent(new PopStateEvent('popstate', { state: null }));
    });
});

afterEach(() => {
    // A closed dialog listens for one more popstate. Use it up.
    window.history.replaceState(null, '', '/elsewhere');
    popState();
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.mocked(router.reload).mockClear();
});

describe('useBackCloses', () => {
    it('adds an entry with the page state when the dialog opens', () => {
        const before = window.history.length;
        renderDialog();

        expect(window.history.length).toBe(before + 1);
        expect(window.history.state).toEqual(page);
    });

    it('closes on Back and gives the entry its page state again', () => {
        const { onBack } = renderDialog();

        window.history.replaceState(null, '');
        popState();

        expect(onBack).toHaveBeenCalledTimes(1);
        expect(window.history.state).toEqual(page);
        expect(window.scrollTo).toHaveBeenCalledWith(0, 0);
    });

    it('goes back itself after Cancel or a save, and keeps the saved page', () => {
        const { rerender, onBack } = renderDialog();
        const saved = { page: { component: 'alerts/Index', props: {} } };

        // Inertia writes the saved page into the entry of the dialog.
        window.history.replaceState(saved, '');
        rerender({ open: false });
        act(() => vi.runAllTimers());

        expect(window.history.back).toHaveBeenCalledTimes(1);
        expect(window.history.state).toEqual(saved);
        expect(onBack).not.toHaveBeenCalled();
    });

    it('does not go back when a link in the dialog left the page', () => {
        const { unmount } = renderDialog();

        window.history.pushState(null, '', '/channels');
        unmount();
        act(() => vi.runAllTimers());

        expect(window.history.back).not.toHaveBeenCalled();
    });

    it('reloads the props when Forward returns to the entry of a closed dialog', () => {
        renderDialog();
        window.history.replaceState(null, '');
        popState();
        expect(router.reload).not.toHaveBeenCalled();

        // Forward stays on the same URL.
        popState();
        expect(router.reload).toHaveBeenCalledOnce();

        // The hook listens one time only.
        popState();
        expect(router.reload).toHaveBeenCalledTimes(1);
    });

    it('does not reload when the next popstate goes to a different page', () => {
        renderDialog();
        window.history.replaceState(null, '');
        popState();

        window.history.replaceState(null, '', '/projects/3/issues');
        popState();

        expect(router.reload).not.toHaveBeenCalled();
    });
});
