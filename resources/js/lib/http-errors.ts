import type { Errors } from '@inertiajs/core';
import { router } from '@inertiajs/react';
import { toast } from 'sonner';

const messages = {
    403: 'You do not have access to do this. Ask an admin for access.',
    404: 'This item does not exist now. Reload the page.',
    419: 'The session expired. Reload the page.',
    422: 'Some values are not valid. Correct them, then try again.',
    429: 'Too many requests. Wait a minute, then try again.',
    500: 'The server had an error. Try again later.',
    other: 'The request failed. Reload the page, then try again.',
} as const;

/** The sentence for a request that does not reach the server. */
export const NETWORK_ERROR_MESSAGE =
    'The connection failed. Check the network, then try again.';

/** One sentence for each HTTP error: what happened, then what to do. */
export function httpErrorMessage(status: number): string {
    if (status >= 500) {
        return messages[500];
    }

    return status in messages
        ? messages[status as keyof typeof messages]
        : messages.other;
}

/**
 * The text of a 422 toast. The server writes the validation messages, so
 * the first one is the most precise text.
 */
export function validationErrorMessage(errors: Errors): string {
    return Object.values(errors)[0] ?? messages[422];
}

/**
 * One page can send many requests that fail together. The text is the id of
 * the toast, so an equal toast takes the place of the first one.
 */
function showError(
    message: string,
    action?: { label: string; onClick: () => void },
): void {
    toast.error(message, { id: message, ...(action && { action }) });
}

/**
 * The one handler for a response that is not an Inertia page (the error
 * pages of Laravel) and for a request that does not reach the server. It
 * shows a toast in place of the Inertia error dialog. A visit can return
 * false from its own `onHttpException` or `onNetworkError` to skip it.
 * Validation errors (422) go to the `onError` callback of the visit. In
 * development, a server error keeps the Inertia dialog, so the developer
 * sees the debug page.
 */
export function registerHttpErrors(): () => void {
    const removeHttpException = router.on('httpException', (event) => {
        const { status } = event.detail.response;

        if (status >= 500 && import.meta.env.DEV) {
            return;
        }

        event.preventDefault();
        showError(
            httpErrorMessage(status),
            status === 419
                ? {
                      label: 'Reload page',
                      onClick: () => window.location.reload(),
                  }
                : undefined,
        );
    });

    const removeNetworkError = router.on('networkError', (event) => {
        event.preventDefault();
        showError(NETWORK_ERROR_MESSAGE);
    });

    return () => {
        removeHttpException();
        removeNetworkError();
    };
}
