import { HttpResponseError } from '@inertiajs/core';
import { useEffect, useEffectEvent, useState } from 'react';

import { httpErrorMessage } from '@/lib/http-errors';
import { SecretMissing } from '@/lib/two-factor-requests';

type SecretRequest<T> = {
    data: T | null;
    /** What failed, for a Try again. Null while it loads or when missing. */
    failure: string | null;
    /** The server has no value to show. A Try again cannot help. */
    missing: boolean;
    retry: () => void;
};

type Result<T> = {
    attempt: number;
    data: T | null;
    failure: string | null;
    missing: boolean;
};

function failed<T>(attempt: number, error: unknown): Result<T> {
    if (error instanceof SecretMissing) {
        return { attempt, data: null, failure: null, missing: true };
    }

    const failure =
        error instanceof HttpResponseError
            ? httpErrorMessage(error.response.status)
            : 'The connection failed. Check the network, then try again.';

    return { attempt, data: null, failure, missing: false };
}

/**
 * Loads a two-factor secret (the setup key or the recovery codes) when the
 * component mounts. The value lives only in the state of this component.
 * It is never an Inertia prop, so it is not in the history state, and a
 * reload does not show it again. A retry ignores the answer of an older
 * attempt.
 */
export function useSecretRequest<T>(load: () => Promise<T>): SecretRequest<T> {
    const [attempt, setAttempt] = useState(0);
    const [result, setResult] = useState<Result<T>>({
        attempt: -1,
        data: null,
        failure: null,
        missing: false,
    });
    const loadNow = useEffectEvent(load);

    useEffect(() => {
        let current = true;

        loadNow().then(
            (data) =>
                current &&
                setResult({ attempt, data, failure: null, missing: false }),
            (error: unknown) => current && setResult(failed(attempt, error)),
        );

        return () => {
            current = false;
        };
    }, [attempt]);

    const done = result.attempt === attempt;

    return {
        data: done ? result.data : null,
        failure: done ? result.failure : null,
        missing: done && result.missing,
        retry: () => setAttempt((value) => value + 1),
    };
}
