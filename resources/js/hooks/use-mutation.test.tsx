import type { VisitOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';
import {
    act,
    fireEvent,
    render,
    renderHook,
    screen,
} from '@testing-library/react';
import { toast } from 'sonner';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import type { IssueStateSnapshot } from '@/lib/issue-state';

vi.mock('@inertiajs/react', () => ({ router: { visit: vi.fn() } }));
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock('@/lib/flashToast', () => ({ flashToastId: () => 'flash-1' }));

const route = { url: '/projects/2/keys/rotate', method: 'post' as const };

function visits() {
    return vi.mocked(router.visit).mock.calls.map(([href, options]) => ({
        href,
        options: options as VisitOptions,
    }));
}

function finish(index: number) {
    act(() => visits()[index].options.onFinish?.({} as never));
}

function flash(index: number, message: string) {
    act(() =>
        visits()[index].options.onFlash?.({
            toast: { type: 'success', message },
        }),
    );
}

function clickUndo() {
    const [, options] = vi.mocked(toast.success).mock.lastCall!;
    const action = options?.action as unknown as { onClick: () => void };
    act(() => action.onClick());
}

const issues: IssueStateSnapshot[] = [
    { id: 3, status: 'unresolved' },
    { id: 4, status: 'muted', muted_until: '2026-01-01T00:00:00Z' },
    { id: 5, status: 'unresolved' },
];

beforeEach(() => {
    vi.mocked(router.visit).mockReset();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
});

describe('useMutation', () => {
    it('sends one request when run is called two times with the same key', () => {
        const { result } = renderHook(() => useMutation());

        act(() => {
            expect(result.current.run('rotate', route)).toBe(true);
            expect(result.current.run('rotate', route)).toBe(false);
        });

        expect(router.visit).toHaveBeenCalledTimes(1);
        expect(result.current.processing('rotate')).toBe(true);
        expect(result.current.processing()).toBe(true);

        finish(0);

        expect(result.current.processing('rotate')).toBe(false);
        act(() => {
            result.current.run('rotate', route);
        });
        expect(router.visit).toHaveBeenCalledTimes(2);
    });

    it('keeps one in-flight flag for each key', () => {
        const { result } = renderHook(() => useMutation());

        act(() => {
            result.current.run('rotate', route);
            result.current.run('delete', route);
        });

        expect(router.visit).toHaveBeenCalledTimes(2);
        finish(0);
        expect(result.current.processing('rotate')).toBe(false);
        expect(result.current.processing('delete')).toBe(true);
    });

    it('drives the loading state of a Button', () => {
        function Rotate() {
            const { run, processing } = useMutation();

            return (
                <Button
                    loading={processing('rotate')}
                    onClick={() => run('rotate', route)}
                >
                    Rotate key
                </Button>
            );
        }

        render(<Rotate />);
        const button = screen.getByRole('button', { name: 'Rotate key' });
        fireEvent.click(button);
        fireEvent.click(button);

        expect(router.visit).toHaveBeenCalledTimes(1);
        expect(button).toHaveAttribute('aria-disabled', 'true');
        expect(button).toHaveAttribute('aria-busy', 'true');

        finish(0);
        expect(button).not.toHaveAttribute('aria-disabled');
        expect(button).not.toHaveAttribute('aria-busy');
    });

    it('shows the first validation message when the caller has no onError', () => {
        const { result } = renderHook(() => useMutation());
        const onError = vi.fn();

        act(() => {
            result.current.run('a', route);
            result.current.run('b', route, { onError });
        });
        act(() => {
            visits()[0].options.onError?.({ name: 'The name is too long.' });
            visits()[1].options.onError?.({ name: 'The name is too long.' });
        });

        expect(toast.error).toHaveBeenCalledTimes(1);
        expect(toast.error).toHaveBeenCalledWith('The name is too long.');
        expect(onError).toHaveBeenCalledOnce();
    });
});

describe('changeIssueState', () => {
    it('adds Undo to the flash toast and sends one bulk call for each previous state', () => {
        const { result } = renderHook(() => useMutation());

        act(() => {
            result.current.changeIssueState('bulk', 2, issues, {
                status: 'resolved',
            });
        });

        expect(visits()[0]).toMatchObject({
            href: { url: '/projects/2/issues/bulk', method: 'post' },
            options: { data: { ids: [3, 4, 5], status: 'resolved' } },
        });

        flash(0, '3 issues resolved.');
        expect(toast.success).toHaveBeenCalledWith('3 issues resolved.', {
            id: 'flash-1',
            duration: 10_000,
            action: expect.objectContaining({ label: 'Undo' }),
        });

        finish(0);
        clickUndo();

        expect(visits()[1]).toMatchObject({
            href: { url: '/projects/2/issues/bulk', method: 'post' },
            options: { data: { ids: [3, 5], status: 'unresolved' } },
        });
        expect(result.current.processing('bulk')).toBe(true);
        expect(router.visit).toHaveBeenCalledTimes(2);

        // The groups run one after the other, so Inertia cancels none.
        finish(1);
        expect(visits()[2]).toMatchObject({
            href: { url: '/projects/2/issues/4/status', method: 'post' },
            options: {
                data: { status: 'muted', muted_until: '2026-01-01T00:00:00Z' },
            },
        });
    });

    it('keeps the page state for the change and its Undo, and passes the caller options', () => {
        const { result } = renderHook(() => useMutation());
        const onSuccess = vi.fn();

        act(() => {
            result.current.changeIssueState(
                'status',
                2,
                [issues[0]],
                { status: 'resolved' },
                { onSuccess },
            );
        });

        expect(visits()[0].options).toMatchObject({
            preserveState: true,
            onSuccess,
        });

        flash(0, 'MOTH-3 resolved.');
        finish(0);
        clickUndo();

        expect(visits()[1].options).toMatchObject({
            preserveState: true,
            data: { status: 'unresolved' },
        });
    });

    it('calls onUndo when the user clicks Undo, and does not send it to Inertia', () => {
        const { result } = renderHook(() => useMutation());
        const onUndo = vi.fn();

        act(() => {
            result.current.changeIssueState(
                'status',
                2,
                [issues[0]],
                { status: 'resolved' },
                { onUndo },
            );
        });

        expect(visits()[0].options).not.toHaveProperty('onUndo');
        flash(0, 'MOTH-3 resolved.');
        finish(0);
        expect(onUndo).not.toHaveBeenCalled();

        clickUndo();

        expect(onUndo).toHaveBeenCalledTimes(1);
        expect(visits()[1].options).not.toHaveProperty('onUndo');
    });

    it('shows a plain message when the server refuses an expired mute, and still sends the other groups', () => {
        const { result } = renderHook(() => useMutation());

        act(() => {
            result.current.changeIssueState('bulk', 2, [issues[1], issues[0]], {
                status: 'resolved',
            });
        });
        flash(0, '2 issues resolved.');
        finish(0);
        clickUndo();

        act(() =>
            visits()[1].options.onError?.({
                muted_until: 'The muted until field must be a date after now.',
            }),
        );
        finish(1);

        expect(toast.error).toHaveBeenCalledWith(
            'Could not undo. The old mute end time is in the past. Set a new mute.',
        );
        expect(visits()[2]).toMatchObject({
            options: { data: { status: 'unresolved' } },
        });
    });

    it('shows a plain message when the old assignee left the organization', () => {
        const { result } = renderHook(() => useMutation());

        act(() => {
            result.current.changeIssueState(
                'assign',
                2,
                [{ id: 3, status: 'unresolved', assignee: { id: 7 } }],
                { assignee_id: 9 },
            );
        });
        flash(0, 'MOTH-3 assigned.');
        finish(0);
        clickUndo();

        expect(visits()[1]).toMatchObject({
            href: { url: '/projects/2/issues/3/assignee', method: 'post' },
            options: { data: { assignee_id: 7 } },
        });
        act(() =>
            visits()[1].options.onError?.({
                assignee_id: 'The assignee must be a member.',
            }),
        );

        expect(toast.error).toHaveBeenCalledWith(
            'Could not undo. The old assignee is not a member now. Choose an assignee.',
        );
    });

    it('offers no Undo when the snapshot does not have the old values', () => {
        const { result } = renderHook(() => useMutation());

        act(() => {
            result.current.changeIssueState(
                'mute',
                2,
                [{ id: 3, status: 'resolved' }],
                { status: 'muted' },
            );
        });
        flash(0, 'MOTH-3 muted.');

        expect(toast.success).not.toHaveBeenCalled();
    });
});
