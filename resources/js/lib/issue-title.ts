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

/**
 * A title with no message is a class only when its name says so. The text
 * `payment.Failed` can be the message of a log event.
 */
function isLoneClass(text: string): boolean {
    return (
        CLASS.test(text) &&
        (SUFFIX.test(shortClass(text)) || /\\|::/.test(text))
    );
}

function split(
    title: string,
    exception: boolean,
): { type: string | null; message: string } {
    // `::` and `C:\` are part of a name. The class ends at a colon and a space.
    const colon = title.search(/:(?: |$)/);
    const type = colon < 0 ? title : title.slice(0, colon);
    const message = colon < 0 ? '' : title.slice(colon + 1).trim();

    return exception && (message ? isClass(type) : isLoneClass(type))
        ? { type, message }
        : { type: null, message: title };
}

/** The full class name of the title, or null for a message event. */
export function issueClass(title: string): string | null {
    return split(title, true).type;
}

/**
 * Line 1: the message. With no message, the short class name. Give
 * `exception` as false when the event has no exception: then the title is a
 * message, and it stays as it is.
 */
export function issueMessage(title: string, exception = true): string {
    const { type, message } = split(title, exception);

    return message || (type === null ? title : shortClass(type));
}

/** `App\Jobs\SyncInventory::handle` becomes `SyncInventory::handle`. */
export function shortCulprit(culprit: string): string {
    return culprit.replace(/^\\?(?:\w+\\)+(?=\w)/, '');
}

/** Between the class and the place in line 2. */
export const ORIGIN_SEPARATOR = ' · ';

type Titled = { title: string; culprit: string | null };

/** The class and the place. Each one is null when line 2 does not have it. */
function origin({ title, culprit }: Titled, exception: boolean) {
    const { type, message } = split(title, exception);

    return { type: message ? type : null, place: culprit || null };
}

function join(...parts: (string | null)[]): string {
    return parts.filter(Boolean).join(ORIGIN_SEPARATOR);
}

/** The short class and the short place, without the parts that line 2 does not have. */
export function originParts(issue: Titled, exception = true): string[] {
    const { type, place } = origin(issue, exception);

    return [type && shortClass(type), place && shortCulprit(place)].filter(
        (part): part is string => part !== null && part !== '',
    );
}

/** Line 2, for example `QueryException · SyncInventory::handle`. */
export function issueOrigin(issue: Titled, exception = true): string | null {
    return join(...originParts(issue, exception)) || null;
}

/**
 * The parts of a name that a line can end with: after `\`, `/`, `::` and a
 * space, and before a capital letter in a word.
 */
export function breakParts(text: string): string[] {
    return text.split(/(?<=\\|\/|::| )|(?<=\p{Ll})(?=\p{Lu})/u);
}

/** The rows that a browser needs for the text in a fixed-width font. */
function rows(text: string, columns: number): number {
    let count = 1;
    let used = 0;

    for (const part of breakParts(text)) {
        // A space at the end of a row takes no width.
        if (used > 0 && used + part.trimEnd().length > columns) {
            count += 1;
            used = 0;
        }

        used += part.length;

        while (used > columns + 1) {
            count += 1;
            used -= columns;
        }
    }

    return count;
}

/**
 * Line 2 in two rows of `columns` characters, for a narrow screen. The
 * function is at the end of the place, so the class is cut first, and then
 * the start of the place.
 */
export function shortOrigin(issue: Titled, columns: number): string | null {
    const full = issueOrigin(issue);

    if (full === null || rows(full, columns) <= 2) {
        return full;
    }

    const { type, place } = origin(issue, true);
    const name = type ? shortClass(type) : '';
    const end = place ? shortCulprit(place) : '';
    // An event can have a name of 1,000 characters. Try only what can fit.
    const most = 2 * columns;

    for (
        let length = Math.min(name.length - 1, most - end.length);
        length > 0;
        length--
    ) {
        const text = join(`${name.slice(0, length)}…`, end);

        if (rows(text, columns) <= 2) {
            return text;
        }
    }

    for (
        let start = Math.max(0, end.length - most);
        start < end.length;
        start++
    ) {
        const text = `${start > 0 || name ? '…' : ''}${end.slice(start)}`;

        if (rows(text, columns) <= 2) {
            return text;
        }
    }

    return full;
}

/** Line 2 with the full names, for the tooltip. */
export function issueOriginTitle(
    issue: Titled,
    exception = true,
): string | undefined {
    const { type, place } = origin(issue, exception);

    return join(type, place) || undefined;
}
