import { router } from '@inertiajs/react';
import {
    useCallback,
    useEffect,
    useRef,
    useState,
    useSyncExternalStore,
} from 'react';

declare global {
    interface Window {
        /** Test hook: the e2e suite sets a short poll interval here. */
        __MOTHTRAP_LIVE_POLL_MS__?: number;
    }
}

export const LIVE_POLL_INTERVAL_MS = 15_000;

/**
 * - `live`: the hook polls.
 * - `paused`: the tab is hidden, or the caller turned it off.
 * - `error`: a request failed. The hook sends nothing until `resume()`.
 *   The page shows "Live updates paused." with a "Resume updates" button,
 *   and announces it in the polite live region.
 */
export type LivePollStatus = 'live' | 'paused' | 'error';

export type LivePollOptions = {
    /** The props to reload, for example `['fresh']`. */
    only: string[];
    /** The query data, read again before each request. */
    data?: () => Record<string, string | number | null>;
    intervalMs?: number;
    /** Set false while a menu is open, a row is selected or the user types. */
    enabled?: boolean;
};

export type LivePoll = {
    status: LivePollStatus;
    resume: () => void;
};

function subscribeToVisibility(onChange: () => void): () => void {
    document.addEventListener('visibilitychange', onChange);

    return () => document.removeEventListener('visibilitychange', onChange);
}

function testInterval(): number | null {
    const value = window.__MOTHTRAP_LIVE_POLL_MS__;

    return typeof value === 'number' && value > 0 ? value : null;
}

/**
 * Reloads some props on an interval with an Inertia partial reload. It
 * never sends a second request while one is in flight. The list itself
 * never reloads: the page polls a small prop such as `fresh`.
 */
export function useLivePoll({
    only,
    data,
    intervalMs,
    enabled = true,
}: LivePollOptions): LivePoll {
    const hidden = useSyncExternalStore(
        subscribeToVisibility,
        () => document.hidden,
        () => false,
    );
    const [failed, setFailed] = useState(false);
    const request = useRef({ only, data });
    const inFlight = useRef(false);
    const pollOnResume = useRef(false);

    useEffect(() => {
        request.current = { only, data };
    }, [only, data]);

    const status: LivePollStatus = failed
        ? 'error'
        : enabled && !hidden
          ? 'live'
          : 'paused';
    const interval = testInterval() ?? intervalMs ?? LIVE_POLL_INTERVAL_MS;

    const poll = useCallback(() => {
        if (inFlight.current) {
            return;
        }

        inFlight.current = true;

        // Return false, so the global error handler shows nothing for a
        // background request. The page shows the paused state.
        const fail = (): false => {
            setFailed(true);

            return false;
        };
        const done = (): void => {
            inFlight.current = false;
        };

        router.reload({
            only: request.current.only,
            data: request.current.data?.(),
            preserveUrl: true,
            preserveErrors: true,
            showProgress: false,
            onHttpException: fail,
            onNetworkError: fail,
            onFinish: done,
            onCancel: done,
        });
    }, []);

    useEffect(() => {
        if (status !== 'live') {
            return;
        }

        if (pollOnResume.current) {
            pollOnResume.current = false;
            poll();
        }

        const timer = window.setInterval(poll, interval);

        return () => window.clearInterval(timer);
    }, [status, interval, poll]);

    const resume = useCallback(() => {
        pollOnResume.current = true;
        setFailed(false);
    }, []);

    return { status, resume };
}
