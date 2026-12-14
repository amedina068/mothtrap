import type { UrlMethodPair } from '@inertiajs/core';
import { http, HttpResponseError } from '@inertiajs/core';
import { useEffect, useEffectEvent, useState } from 'react';

import { httpErrorMessage } from '@/lib/http-errors';

/** The server has no value to show, for example after a setup ended. */
export class SecretMissing extends Error {}

/** Sends a JSON request with the CSRF header and parses the answer. */
export async function requestJson<T>(route: UrlMethodPair): Promise<T> {
    const response = await http.getClient().request({
        method: route.method,
        url: route.url,
        headers: { Accept: 'application/json' },
    });

    return JSON.parse(response.data) as T;
}

function failureMessage(error: unknown): string {
    if (error instanceof SecretMissing) {
        return error.message;
    }

    return error instanceof HttpResponseError
        ? httpErrorMessage(error.response.status)
        : 'The connection failed. Check the network, then try again.';
}

type SecretRequest<T> = {
    data: T | null;
    failure: string | null;
    retry: () => void;
};

/**
 * Loads a two-factor secret (the setup key or the recovery codes) when the
 * component mounts. The value lives only in the state of this component.
 * It is never an Inertia prop, so it is not in the history state, and a
 * reload does not show it again.
 */
export function useSecretRequest<T>(load: () => Promise<T>): SecretRequest<T> {
    const [attempt, setAttempt] = useState(0);
    const [result, setResult] = useState<{
        attempt: number;
        data: T | null;
        failure: string | null;
    }>({ attempt: -1, data: null, failure: null });
    const loadNow = useEffectEvent(load);

    useEffect(() => {
        let current = true;

        loadNow().then(
            (data) => current && setResult({ attempt, data, failure: null }),
            (error: unknown) =>
                current &&
                setResult({
                    attempt,
                    data: null,
                    failure: failureMessage(error),
                }),
        );

        return () => {
            current = false;
        };
    }, [attempt]);

    const done = result.attempt === attempt;

    return {
        data: done ? result.data : null,
        failure: done ? result.failure : null,
        retry: () => setAttempt((value) => value + 1),
    };
}
