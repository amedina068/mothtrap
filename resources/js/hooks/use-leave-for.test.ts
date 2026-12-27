import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { SLOW_AFTER_MS, useLeaveFor } from '@/hooks/use-leave-for';
import {
    forgetRemembered,
    navigate,
    resetInertiaMock,
} from '@/test/inertia-mock';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

const KEY = 'state-1';

function submit(hook: { onSubmit: (event: Event) => void }): Event {
    const event = new Event('submit', { cancelable: true });
    act(() => hook.onSubmit(event));

    return event;
}

function violate(directive: string): void {
    const event = Object.assign(new Event('securitypolicyviolation'), {
        effectiveDirective: directive,
    });
    act(() => void document.dispatchEvent(event));
}

beforeEach(() => {
    resetInertiaMock();
    vi.useFakeTimers();
});

afterEach(() => {
    vi.useRealTimers();
});

describe('useLeaveFor', () => {
    it('leaves the page, then tells when the other site does not open', () => {
        const { result } = renderHook(() => useLeaveFor(600, KEY));
        expect(result.current.state).toBe('ready');

        expect(submit(result.current).defaultPrevented).toBe(false);
        expect(result.current.state).toBe('leaving');

        act(() => void vi.advanceTimersByTime(SLOW_AFTER_MS));
        expect(result.current.state).toBe('slow');
    });

    it('tells at once when the CSP blocks the form, and only the form', () => {
        const { result } = renderHook(() => useLeaveFor(600, KEY));

        violate('img-src');
        expect(result.current.state).toBe('ready');

        submit(result.current);
        violate('form-action');
        expect(result.current.state).toBe('blocked');
    });

    it('expires, and then does not leave the page', () => {
        const { result } = renderHook(() => useLeaveFor(600, KEY));

        act(() => void vi.advanceTimersByTime(600_000));
        expect(result.current.state).toBe('expired');
    });

    it('reads the clock at the submit, because sleep stops the timer', () => {
        const { result } = renderHook(() => useLeaveFor(600, KEY));

        vi.setSystemTime(Date.now() + 600_000);
        expect(submit(result.current).defaultPrevented).toBe(true);
        expect(result.current.state).toBe('expired');
    });

    it('is ready again after Back from the other site', () => {
        const { result } = renderHook(() => useLeaveFor(600, KEY));
        submit(result.current);

        const event = Object.assign(new Event('pageshow'), { persisted: true });
        act(() => void window.dispatchEvent(event));
        expect(result.current.state).toBe('ready');
    });

    it('keeps the deadline of the first load after Back', () => {
        const first = renderHook(() => useLeaveFor(600, KEY));
        const { deadline } = first.result.current;
        first.unmount();
        act(() => void vi.advanceTimersByTime(400_000));

        // The history gives the same props again, with the old 600 seconds.
        const second = renderHook(() => useLeaveFor(600, KEY));
        expect(second.result.current.deadline).toBe(deadline);
        expect(second.result.current.state).toBe('ready');

        act(() => void vi.advanceTimersByTime(200_000));
        expect(second.result.current.state).toBe('expired');
    });

    it('keeps the deadline when the first load clears the history entry', () => {
        const first = renderHook(() => useLeaveFor(600, KEY));
        const { deadline } = first.result.current;
        forgetRemembered();
        navigate('initial');
        first.unmount();
        act(() => void vi.advanceTimersByTime(400_000));

        const second = renderHook(() => useLeaveFor(600, KEY));
        expect(second.result.current.deadline).toBe(deadline);
    });

    it('does not write the deadline to the entry of another page', () => {
        const first = renderHook(() => useLeaveFor(600, KEY));
        const { deadline } = first.result.current;
        forgetRemembered();
        navigate('visit');
        first.unmount();
        act(() => void vi.advanceTimersByTime(400_000));

        const second = renderHook(() => useLeaveFor(600, KEY));
        expect(second.result.current.deadline).not.toBe(deadline);
    });

    it('starts as expired when the deadline passed', () => {
        renderHook(() => useLeaveFor(600, KEY)).unmount();
        vi.setSystemTime(Date.now() + 600_000);

        const { result } = renderHook(() => useLeaveFor(600, KEY));
        expect(result.current.state).toBe('expired');
    });

    it('gives another setup its own deadline', () => {
        renderHook(() => useLeaveFor(600, KEY)).unmount();
        vi.setSystemTime(Date.now() + 600_000);

        const { result } = renderHook(() => useLeaveFor(600, 'state-2'));
        expect(result.current.state).toBe('ready');
    });
});
