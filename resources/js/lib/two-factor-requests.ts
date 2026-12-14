import type { UrlMethodPair } from '@inertiajs/core';
import { http, HttpResponseError } from '@inertiajs/core';

/**
 * The server has no secret to show: the setup ended, or the short window
 * for the recovery codes closed. A new request cannot get it, so the page
 * offers no Try again.
 */
export class SecretMissing extends Error {}

/**
 * Sends a JSON request with the CSRF header and parses the answer. A 404
 * throws `SecretMissing`.
 */
export async function requestJson<T>(route: UrlMethodPair): Promise<T> {
    try {
        const response = await http.getClient().request({
            method: route.method,
            url: route.url,
            headers: { Accept: 'application/json' },
        });

        return JSON.parse(response.data) as T;
    } catch (error) {
        if (
            error instanceof HttpResponseError &&
            error.response.status === 404
        ) {
            throw new SecretMissing();
        }

        throw error;
    }
}
