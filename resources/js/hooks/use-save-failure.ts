import { useCallback, useMemo, useState } from 'react';

import { httpErrorMessage } from '@/lib/http-errors';

const NETWORK_FAILURE =
    'The connection failed. Check the network, then try again.';

/**
 * The failure of a form save that is not a validation error. Give
 * `handlers` to the submit options. They keep the message for
 * `SaveFailureBanner` and stop the global error toast.
 */
export function useSaveFailure() {
    const [failure, setFailure] = useState<string | null>(null);
    const clear = useCallback(() => setFailure(null), []);
    const handlers = useMemo(
        () => ({
            onHttpException: (response: { status: number }) => {
                setFailure(httpErrorMessage(response.status));

                return false;
            },
            onNetworkError: () => {
                setFailure(NETWORK_FAILURE);

                return false;
            },
        }),
        [],
    );

    return { failure, clear, handlers };
}
