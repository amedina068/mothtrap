import type { VisitOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';
import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { useConfirmRemoval } from '@/hooks/use-confirm-removal';

vi.mock('@inertiajs/react', () => ({ router: { visit: vi.fn() } }));
vi.mock('sonner', () => ({ toast: { error: vi.fn() } }));

type Row = { id: number; name: string };

const ana: Row = { id: 4, name: 'Ana' };
const ben: Row = { id: 5, name: 'Ben' };

const destroy = (row: Row) => ({
    url: `/rows/${row.id}`,
    method: 'delete' as const,
});

function lastVisit() {
    const [route, options] = vi.mocked(router.visit).mock.lastCall!;

    return { route, options: options as VisitOptions };
}

beforeEach(() => {
    vi.mocked(router.visit).mockReset();
});

describe('useConfirmRemoval', () => {
    it('starts closed with no target', () => {
        const { result } = renderHook(() => useConfirmRemoval(destroy));

        expect(result.current.target).toBeNull();
        expect(result.current.dialog.open).toBe(false);
        expect(result.current.dialog.processing).toBe(false);
    });

    it('opens on ask and keeps the target after the close', () => {
        const { result } = renderHook(() => useConfirmRemoval(destroy));

        act(() => result.current.ask(ana));
        expect(result.current.target).toBe(ana);
        expect(result.current.dialog.open).toBe(true);

        act(() => result.current.dialog.onOpenChange(false));
        expect(result.current.dialog.open).toBe(false);
        // The title keeps the name while the dialog animates out.
        expect(result.current.target).toBe(ana);
    });

    it('removes the target with preserveState and closes on success', () => {
        const { result } = renderHook(() => useConfirmRemoval(destroy));

        act(() => result.current.ask(ben));
        act(() => result.current.dialog.onConfirm());

        const { route, options } = lastVisit();
        expect(route).toEqual({ url: '/rows/5', method: 'delete' });
        expect(options.preserveState).toBe(true);
        expect(result.current.dialog.processing).toBe(true);
        expect(result.current.dialog.open).toBe(true);

        act(() => {
            options.onSuccess?.({} as never);
            options.onFinish?.({} as never);
        });
        expect(result.current.dialog.open).toBe(false);
        expect(result.current.dialog.processing).toBe(false);
    });

    it('stays open after a failed request, so the user can try again', () => {
        const { result } = renderHook(() => useConfirmRemoval(destroy));

        act(() => result.current.ask(ana));
        act(() => result.current.dialog.onConfirm());
        act(() => lastVisit().options.onFinish?.({} as never));

        expect(result.current.dialog.open).toBe(true);
        expect(result.current.dialog.processing).toBe(false);
    });

    it('sends one request for a double click', () => {
        const { result } = renderHook(() => useConfirmRemoval(destroy));

        act(() => result.current.ask(ana));
        act(() => {
            result.current.dialog.onConfirm();
            result.current.dialog.onConfirm();
        });

        expect(router.visit).toHaveBeenCalledTimes(1);
    });

    it('sends nothing with no target', () => {
        const { result } = renderHook(() => useConfirmRemoval(destroy));

        act(() => result.current.dialog.onConfirm());

        expect(router.visit).not.toHaveBeenCalled();
    });
});
