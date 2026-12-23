import { useEffect, useRef, useState } from 'react';

/** How long the other site can take to open before the page shows help. */
export const SLOW_AFTER_MS = 10_000;

/**
 * - `ready`: the user can continue.
 * - `leaving`: the browser opens the other site.
 * - `slow`: the browser is still here after `SLOW_AFTER_MS`.
 * - `blocked`: the Content-Security-Policy of this document stopped the post.
 * - `expired`: the step is not valid any more.
 */
export type LeaveState = 'ready' | 'leaving' | 'slow' | 'blocked' | 'expired';

/**
 * The state of a plain HTML form that posts to another site. A browser shows
 * nothing when it blocks such a post, so this hook reads the violation event.
 * `lifetimeSeconds` is the time that the step stays valid after the load.
 */
export function useLeaveFor(lifetimeSeconds: number) {
    const [state, setState] = useState<LeaveState>('ready');
    const deadline = useRef(Infinity);

    useEffect(() => {
        deadline.current = Date.now() + lifetimeSeconds * 1000;
        const timer = window.setTimeout(
            () => setState('expired'),
            lifetimeSeconds * 1000,
        );

        return () => window.clearTimeout(timer);
    }, [lifetimeSeconds]);

    useEffect(() => {
        const onViolation = (event: SecurityPolicyViolationEvent) => {
            if (event.effectiveDirective === 'form-action') {
                setState('blocked');
            }
        };
        // Back from the other site can show this same page again.
        const onPageShow = (event: PageTransitionEvent) => {
            if (event.persisted) {
                setState(Date.now() < deadline.current ? 'ready' : 'expired');
            }
        };

        document.addEventListener('securitypolicyviolation', onViolation);
        window.addEventListener('pageshow', onPageShow);

        return () => {
            document.removeEventListener(
                'securitypolicyviolation',
                onViolation,
            );
            window.removeEventListener('pageshow', onPageShow);
        };
    }, []);

    useEffect(() => {
        if (state !== 'leaving') {
            return;
        }

        const timer = window.setTimeout(() => setState('slow'), SLOW_AFTER_MS);

        return () => window.clearTimeout(timer);
    }, [state]);

    /** Give it to `onSubmit`. A step that expired does not leave the page. */
    const onSubmit = (event: { preventDefault: () => void }) => {
        // A computer that sleeps also stops the timer, so read the clock.
        if (Date.now() >= deadline.current) {
            event.preventDefault();
            setState('expired');

            return;
        }

        setState('leaving');
    };

    return { state, onSubmit };
}
