import { act, renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { useListFailure, useSaveFailure } from '@/hooks/use-request-failure';

describe('useListFailure', () => {
    it('starts with no failure', () => {
        const { result } = renderHook(() => useListFailure());

        expect(result.current.failure).toBeNull();
    });

    it('keeps the URL and the HTTP message, and stops the global toast', () => {
        const { result } = renderHook(() => useListFailure());

        let handled: boolean | void = undefined;
        act(() => {
            handled = result.current
                .handlersFor('/projects/7/releases?page=2')
                .onHttpException({ status: 500 });
        });

        expect(handled).toBe(false);
        expect(result.current.failure).toEqual({
            href: '/projects/7/releases?page=2',
            message: 'The server had an error. Try again later.',
        });
    });

    it('keeps the URL and the network message, and stops the global toast', () => {
        const { result } = renderHook(() => useListFailure());

        let handled: boolean | void = undefined;
        act(() => {
            handled = result.current
                .handlersFor('/projects/7/issues?page=3')
                .onNetworkError();
        });

        expect(handled).toBe(false);
        expect(result.current.failure).toEqual({
            href: '/projects/7/issues?page=3',
            message:
                'The connection failed. Check the network, then try again.',
        });
    });

    it('clears the failure', () => {
        const { result } = renderHook(() => useListFailure());

        act(() => {
            result.current.handlersFor('/a').onNetworkError();
        });
        act(() => result.current.clear());

        expect(result.current.failure).toBeNull();
    });

    it('gives stable functions across renders', () => {
        const { result, rerender } = renderHook(() => useListFailure());
        const { clear, handlersFor } = result.current;

        rerender();

        expect(result.current.clear).toBe(clear);
        expect(result.current.handlersFor).toBe(handlersFor);
    });
});

describe('useSaveFailure', () => {
    it('keeps the HTTP message, and stops the global toast', () => {
        const { result } = renderHook(() => useSaveFailure());

        let handled: boolean | void = undefined;
        act(() => {
            handled = result.current.handlers.onHttpException({ status: 503 });
        });

        expect(handled).toBe(false);
        expect(result.current.failure).toBe(
            'The server had an error. Try again later.',
        );
    });

    it('keeps the network message, then clears it', () => {
        const { result } = renderHook(() => useSaveFailure());

        act(() => {
            result.current.handlers.onNetworkError();
        });
        expect(result.current.failure).toBe(
            'The connection failed. Check the network, then try again.',
        );

        act(() => result.current.clear());
        expect(result.current.failure).toBeNull();
    });

    it('gives the same handlers across renders', () => {
        const { result, rerender } = renderHook(() => useSaveFailure());
        const { clear, handlers } = result.current;

        rerender();

        expect(result.current.clear).toBe(clear);
        expect(result.current.handlers).toBe(handlers);
    });
});
