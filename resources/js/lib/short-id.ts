/**
 * The shape of a short issue id: a prefix of 2 to 10 letters or digits
 * that starts with a letter, a dash and the issue id, for example
 * `MOTH-48213`. The server checks the prefix of the instance.
 */
const SHORT_ID = /^[a-z][a-z0-9]{1,9}-\d+$/i;

export function looksLikeShortId(text: string): boolean {
    return SHORT_ID.test(text);
}
