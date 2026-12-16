import type { ReloadOptions } from '@inertiajs/core';
import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { LivePollOptions } from '@/hooks/use-live-poll';
import { LIVE_POLL_INTERVAL_MS, useLivePoll } from '@/hooks/use-live-poll';

const { reload } = vi.hoisted(() => ({
    reload: vi.fn<(options: ReloadOptions) => void>(),
}));

vi.mock('@inertiajs/react', () => ({ router: { reload } }));

const INTERVAL = 1_000;
let hidden = false;

function setHidden(value: boolean): void {
    hidden = value;
    act(() => {
        document.dispatchEvent(new Event('visibilitychange'));
    });
}

function lastRequest(): ReloadOptions {
    const options = reload.mock.lastCall?.[0];

    if (options === undefined) {
        throw new Error('No request was sent.');
    }

    return options;
}

function tick(ms = INTERVAL): void {
    act(() => {
        vi.advanceTimersByTime(ms);
    });
}

function finish(): void {
    act(() => {
        lastRequest().onFinish?.({} as never);
    });
}

function start(options: Partial<LivePollOptions> = {}) {
    return renderHook((props: Partial<LivePollOptions>) =>
        useLivePoll({
            only: ['fresh'],
            data: () => ({ since: '2026-12-12T10:00:00Z' }),
            intervalMs: INTERVAL,
            ...options,
            ...props,
        }),
    );
}

beforeEach(() => {
    vi.useFakeTimers();
    hidden = false;
    Object.defineProperty(document, 'hidden', {
        configurable: true,
        get: () => hidden,
    });
});

afterEach(() => {
    vi.useRealTimers();
    reload.mockReset();
    delete window.__RUSTYBAR_LIVE_POLL_MS__;
});

describe('useLivePoll', () => {
    it('reloads only the given props after each interval', () => {
        const { result } = start();

        expect(result.current.status).toBe('live');
        tick(INTERVAL - 1);
        expect(reload).not.toHaveBeenCalled();

        tick(1);
        expect(reload).toHaveBeenCalledTimes(1);
        expect(lastRequest()).toMatchObject({
            only: ['fresh'],
            data: { since: '2026-12-12T10:00:00Z' },
            preserveUrl: true,
            preserveErrors: true,
            showProgress: false,
        });

        finish();
        tick();
        expect(reload).toHaveBeenCalledTimes(2);
    });

    it('sends no second request while the first is in flight', () => {
        start();

        tick(INTERVAL * 5);
        expect(reload).toHaveBeenCalledTimes(1);

        finish();
        tick();
        expect(reload).toHaveBeenCalledTimes(2);
    });

    it('sends the next request after a cancelled one', () => {
        start();

        tick();
        act(() => {
            lastRequest().onCancel?.();
        });
        tick();

        expect(reload).toHaveBeenCalledTimes(2);
    });

    it('reads the newest data for each request', () => {
        const { rerender } = start();

        rerender({ data: () => ({ since: '2026-12-12T11:00:00Z' }) });
        tick();

        expect(lastRequest().data).toEqual({ since: '2026-12-12T11:00:00Z' });
    });

    it('pauses while the tab is hidden and goes on when it shows', () => {
        const { result } = start();

        setHidden(true);
        expect(result.current.status).toBe('paused');
        tick(INTERVAL * 5);
        expect(reload).not.toHaveBeenCalled();

        setHidden(false);
        expect(result.current.status).toBe('live');
        tick();
        expect(reload).toHaveBeenCalledTimes(1);
    });

    it('pauses while the caller turns it off', () => {
        const { result, rerender } = start({ enabled: false });

        expect(result.current.status).toBe('paused');
        tick(INTERVAL * 5);
        expect(reload).not.toHaveBeenCalled();

        rerender({ enabled: true });
        tick();
        expect(reload).toHaveBeenCalledTimes(1);
    });

    it.each([
        [
            'an HTTP error',
            (options: ReloadOptions) => options.onHttpException?.({} as never),
        ],
        [
            'a network error',
            (options: ReloadOptions) =>
                options.onNetworkError?.(new Error('offline') as never),
        ],
    ])('stops after %s and sends nothing until resume', (_name, failWith) => {
        const { result } = start();

        tick();
        let handled: unknown;
        act(() => {
            handled = failWith(lastRequest());
        });
        finish();

        // false stops the global error handler for a background poll.
        expect(handled).toBe(false);
        expect(result.current.status).toBe('error');
        tick(INTERVAL * 10);
        expect(reload).toHaveBeenCalledTimes(1);

        act(() => {
            result.current.resume();
        });

        expect(result.current.status).toBe('live');
        expect(reload).toHaveBeenCalledTimes(2);
    });

    it('sends no request after unmount', () => {
        const { unmount } = start();

        unmount();
        tick(INTERVAL * 5);

        expect(reload).not.toHaveBeenCalled();
    });

    it('uses the interval of the test hook before the option', () => {
        window.__RUSTYBAR_LIVE_POLL_MS__ = 50;
        start({ intervalMs: 60_000 });

        tick(50);

        expect(reload).toHaveBeenCalledTimes(1);
    });

    it('uses the default interval without an option', () => {
        start({ intervalMs: undefined });

        tick(LIVE_POLL_INTERVAL_MS - 1);
        expect(reload).not.toHaveBeenCalled();
        tick(1);
        expect(reload).toHaveBeenCalledTimes(1);
    });
});
