/** The length of a short commit id. */
const SHORT = 7;

/**
 * The text of a release on a page. A release that is a full commit id (40
 * characters) shows 7 characters. Each other release shows in full.
 */
export function shortRelease(release: string): string {
    return /^[0-9a-f]{40}$/i.test(release) ? release.slice(0, SHORT) : release;
}
