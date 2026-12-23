import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { SLOW_AFTER_MS, useLeaveFor } from '@/hooks/use-leave-for';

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
    vi.useFakeTimers();
});

afterEach(() => {
    vi.useRealTimers();
});

describe('useLeaveFor', () => {
    it('leaves the page, then tells when the other site does not open', () => {
        const { result } = renderHook(() => useLeaveFor(600));
        expect(result.current.state).toBe('ready');

        expect(submit(result.current).defaultPrevented).toBe(false);
        expect(result.current.state).toBe('leaving');

        act(() => void vi.advanceTimersByTime(SLOW_AFTER_MS));
        expect(result.current.state).toBe('slow');
    });

    it('tells at once when the CSP blocks the form, and only the form', () => {
        const { result } = renderHook(() => useLeaveFor(600));

        violate('img-src');
        expect(result.current.state).toBe('ready');

        submit(result.current);
        violate('form-action');
        expect(result.current.state).toBe('blocked');
    });

    it('expires, and then does not leave the page', () => {
        const { result } = renderHook(() => useLeaveFor(600));

        act(() => void vi.advanceTimersByTime(600_000));
        expect(result.current.state).toBe('expired');
    });

    it('reads the clock at the submit, because sleep stops the timer', () => {
        const { result } = renderHook(() => useLeaveFor(600));

        vi.setSystemTime(Date.now() + 600_000);
        expect(submit(result.current).defaultPrevented).toBe(true);
        expect(result.current.state).toBe('expired');
    });

    it('is ready again after Back from the other site', () => {
        const { result } = renderHook(() => useLeaveFor(600));
        submit(result.current);

        const event = Object.assign(new Event('pageshow'), { persisted: true });
        act(() => void window.dispatchEvent(event));
        expect(result.current.state).toBe('ready');
    });
});
