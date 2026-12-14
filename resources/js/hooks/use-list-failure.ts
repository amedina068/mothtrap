import { useCallback, useState } from 'react';

import { httpErrorMessage } from '@/lib/http-errors';

const NETWORK_FAILURE =
    'The connection failed. Check the network, then try again.';

/** A list visit that did not load: its URL and what to tell the user. */
export type ListFailure = { href: string; message: string };

/**
 * The failure of a list visit, for example a page change. Give
 * `handlersFor(href)` to the visit options. The handlers keep the URL for
 * a retry and the message for `ErrorState`, and stop the global error
 * toast. Call `clear` when a visit loads.
 */
export function useListFailure() {
    const [failure, setFailure] = useState<ListFailure | null>(null);
    const clear = useCallback(() => setFailure(null), []);
    const handlersFor = useCallback(
        (href: string) => ({
            onHttpException: (response: { status: number }) => {
                setFailure({
                    href,
                    message: httpErrorMessage(response.status),
                });

                return false;
            },
            onNetworkError: () => {
                setFailure({ href, message: NETWORK_FAILURE });

                return false;
            },
        }),
        [],
    );

    return { failure, clear, handlersFor };
}
