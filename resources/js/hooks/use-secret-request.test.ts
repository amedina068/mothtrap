import { act, renderHook, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { useSecretRequest } from '@/hooks/use-secret-request';
import { SecretMissing } from '@/lib/two-factor-requests';

/** A promise that the test resolves or rejects. */
function deferred<T>() {
    let resolve!: (value: T) => void;
    let reject!: (error: unknown) => void;
    const promise = new Promise<T>((yes, no) => {
        resolve = yes;
        reject = no;
    });

    return { promise, resolve, reject };
}

describe('useSecretRequest', () => {
    it('loads the value when it mounts', async () => {
        const { result } = renderHook(() =>
            useSecretRequest(() => Promise.resolve(['code-1'])),
        );

        expect(result.current.data).toBeNull();
        await waitFor(() => expect(result.current.data).toEqual(['code-1']));
        expect(result.current.failure).toBeNull();
        expect(result.current.missing).toBe(false);
    });

    it('loads again on retry after a failure', async () => {
        const load = vi
            .fn()
            .mockRejectedValueOnce(new Error('offline'))
            .mockResolvedValueOnce('key');
        const { result } = renderHook(() => useSecretRequest(load));

        await waitFor(() =>
            expect(result.current.failure).toBe(
                'The connection failed. Check the network, then try again.',
            ),
        );

        act(() => result.current.retry());
        expect(result.current.failure).toBeNull();
        await waitFor(() => expect(result.current.data).toBe('key'));
        expect(load).toHaveBeenCalledTimes(2);
    });

    it('ignores the answer of an older attempt', async () => {
        const first = deferred<string>();
        const second = deferred<string>();
        const load = vi
            .fn()
            .mockReturnValueOnce(first.promise)
            .mockReturnValueOnce(second.promise);
        const { result } = renderHook(() => useSecretRequest(load));

        act(() => result.current.retry());
        await act(async () => second.resolve('new'));
        await act(async () => first.resolve('old'));

        expect(result.current.data).toBe('new');
    });

    it('says that the value is missing, with no failure text', async () => {
        const { result } = renderHook(() =>
            useSecretRequest(() => Promise.reject(new SecretMissing())),
        );

        await waitFor(() => expect(result.current.missing).toBe(true));
        expect(result.current.failure).toBeNull();
        expect(result.current.data).toBeNull();
    });
});
