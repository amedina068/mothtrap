import { useCallback, useMemo, useState } from 'react';

import { httpErrorMessage, NETWORK_ERROR_MESSAGE } from '@/lib/http-errors';

/**
 * The visit handlers that keep a failure on the page and stop the global
 * error toast. `report` gets the sentence for the user.
 */
function failureHandlers(report: (message: string) => void) {
    return {
        onHttpException: (response: { status: number }) => {
            report(httpErrorMessage(response.status));

            return false;
        },
        onNetworkError: () => {
            report(NETWORK_ERROR_MESSAGE);

            return false;
        },
    };
}

/**
 * The failure of a form save that is not a validation error. Give
 * `handlers` to the submit options. The message goes to
 * `SaveFailureBanner`, and Try again submits the form again.
 */
export function useSaveFailure() {
    const [failure, setFailure] = useState<string | null>(null);
    const clear = useCallback(() => setFailure(null), []);
    const handlers = useMemo(() => failureHandlers(setFailure), []);

    return { failure, clear, handlers };
}

/** A list visit that did not load: its URL and what to tell the user. */
export type ListFailure = { href: string; message: string };

/**
 * The failure of a list visit, for example a page change. Give
 * `handlersFor(href)` to the visit options. The failure keeps the URL for
 * the Retry of `ErrorState`. Call `clear` when a visit loads.
 */
export function useListFailure() {
    const [failure, setFailure] = useState<ListFailure | null>(null);
    const clear = useCallback(() => setFailure(null), []);
    const handlersFor = useCallback(
        (href: string) =>
            failureHandlers((message) => setFailure({ href, message })),
        [],
    );

    return { failure, clear, handlersFor };
}
