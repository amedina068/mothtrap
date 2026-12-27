import { router, useRemember } from '@inertiajs/react';
import { useEffect, useState } from 'react';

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
 *
 * Back gives the props of the first load again, with the old lifetime. So the
 * history entry keeps the deadline. `step` names the step, because a reload
 * keeps the entry too and can bring a new step.
 */
export function useLeaveFor(lifetimeSeconds: number, step: string) {
    const [loadDeadline] = useState(() => Date.now() + lifetimeSeconds * 1000);
    const key = `github-manifest:deadline:${step}`;
    const [deadline] = useRemember(loadDeadline, key);
    const [state, setState] = useState<LeaveState>(() =>
        Date.now() < deadline ? 'ready' : 'expired',
    );

    // After a redirect that loads a new document, Inertia writes the history
    // entry again with no remembered state. This can occur after `useRemember`
    // wrote the deadline. The `initial` event comes after that write.
    useEffect(
        () =>
            router.on('navigate', (event) => {
                if (event.detail.type === 'initial') {
                    router.remember(deadline, key);
                }
            }),
        [deadline, key],
    );

    useEffect(() => {
        const timer = window.setTimeout(
            () => setState('expired'),
            Math.max(0, deadline - Date.now()),
        );

        return () => window.clearTimeout(timer);
    }, [deadline]);

    useEffect(() => {
        const onViolation = (event: SecurityPolicyViolationEvent) => {
            if (event.effectiveDirective === 'form-action') {
                setState('blocked');
            }
        };
        // Back from the other site can show this same page again.
        const onPageShow = (event: PageTransitionEvent) => {
            if (event.persisted) {
                setState(Date.now() < deadline ? 'ready' : 'expired');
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
    }, [deadline]);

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
        if (Date.now() >= deadline) {
            event.preventDefault();
            setState('expired');

            return;
        }

        setState('leaving');
    };

    return { state, deadline, onSubmit };
}
