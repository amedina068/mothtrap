/**
 * The server stores the title of an issue as `Class: message`. The page and
 * the issue list show the message first, and the class with the place in
 * line 2. The stored title does not change: the API, the MCP server and the
 * alerts use it.
 */

/** One name, or names with `\`, `::`, `.` or `/` between them. */
const CLASS =
    /^[*&]?(?:[\p{L}_$][\p{L}\d_$-]*(?:\\|::|\.|\/))*[\p{L}_$][\p{L}\d_$]*$/u;
const SUFFIX = /(?:Error|Exception)$/;
/** `TypeError` or `UnhandledRejection`, not `Deprecated` or `HTTP`. */
const CAMEL_CASE = /^\p{Lu}.*\p{Ll}.*\p{Lu}|^\p{Lu}\p{Lu}.*\p{Ll}/u;

function shortClass(name: string): string {
    return name.split(/\\|::|\.|\//).pop() || name;
}

function isClass(text: string): boolean {
    if (!CLASS.test(text)) {
        return false;
    }

    const last = shortClass(text);

    return (
        text.startsWith('*') ||
        SUFFIX.test(last) ||
        CAMEL_CASE.test(last) ||
        (last !== text && /^\p{Lu}/u.test(last))
    );
}

function split(title: string): { type: string | null; message: string } {
    // `::` and `C:\` are part of a name. The class ends at a colon and a space.
    const colon = title.search(/:(?: |$)/);
    const type = colon < 0 ? title : title.slice(0, colon);

    if (!isClass(type)) {
        return { type: null, message: title };
    }

    return {
        type,
        message: colon < 0 ? '' : title.slice(colon + 1).trim(),
    };
}

/** The full class name of the title, or null for a message event. */
export function issueClass(title: string): string | null {
    return split(title).type;
}

/** Line 1: the message. With no message, the short class name. */
export function issueMessage(title: string): string {
    const { type, message } = split(title);

    return message || (type === null ? title : shortClass(type));
}

/** `App\Jobs\SyncInventory::handle` becomes `SyncInventory::handle`. */
export function shortCulprit(culprit: string): string {
    return culprit.replace(/^\\?(?:\w+\\)+(?=\w)/, '');
}

type Titled = { title: string; culprit: string | null };

function origin(
    { title, culprit }: Titled,
    name: (type: string) => string,
    place: (culprit: string) => string,
): string | null {
    const { type, message } = split(title);
    const parts = [
        type !== null && message !== '' && name(type),
        culprit && place(culprit),
    ];

    return parts.filter(Boolean).join(' · ') || null;
}

/** Line 2, for example `QueryException · SyncInventory::handle`. */
export function issueOrigin(issue: Titled): string | null {
    return origin(issue, shortClass, shortCulprit);
}

/** Line 2 with the full names, for the tooltip. */
export function issueOriginTitle(issue: Titled): string | undefined {
    const same = (text: string) => text;

    return origin(issue, same, same) ?? undefined;
}
