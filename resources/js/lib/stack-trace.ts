import { asText } from '@/lib/format';
import type { ExceptionValue, Frame } from '@/types/issues';

export function frameFunction(frame: Frame): string {
    return asText(frame.function) ?? 'anonymous function';
}

/**
 * The file and the line, for example "app/Jobs/Sync.php:42:7". The file of an
 * inline script is a page: "inline script in https://shop.example.com/cart:262".
 */
export function frameLocation(frame: Frame): string {
    const path =
        asText(frame.filename) ??
        asText(frame.abs_path) ??
        asText(frame.module) ??
        '<unknown>';
    const file = frame.inline_script ? `inline script in ${path}` : path;
    const line = asText(frame.lineno);
    const column = asText(frame.colno);

    if (!line) {
        return file;
    }

    return column ? `${file}:${line}:${column}` : `${file}:${line}`;
}

/**
 * The name of the source box: the file name and the line. The full path is
 * in the frame row, and a screen reader does not read it again.
 */
export function sourceLabel(frame: Frame): string {
    const path = asText(frame.filename) ?? asText(frame.abs_path) ?? '';
    const file = frame.inline_script
        ? 'the inline script'
        : path.split(/[\\/]/).pop() || frameLocation(frame);
    const line = asText(frame.lineno);

    return line ? `Source of ${file}, line ${line}` : `Source of ${file}`;
}

export type SourceLink = {
    url: string;
    /** The accessible name, for example "Open app/Jobs/Sync.php line 42 on GitHub". */
    label: string;
    /** True when the link opens the default branch, not the commit. */
    branch: boolean;
};

/**
 * The code link of the frame. The server builds the URL. The page shows it
 * only when it is an `https://` URL.
 */
export function sourceLink(frame: Frame): SourceLink | null {
    const url = frame.source_url;

    if (typeof url !== 'string' || !url.startsWith('https://')) {
        return null;
    }

    const path = asText(frame.filename) ?? asText(frame.abs_path) ?? 'the file';
    const line = asText(frame.lineno);

    return {
        url,
        label: line
            ? `Open ${path} line ${line} on GitHub`
            : `Open ${path} on GitHub`,
        branch: frame.source_ref === 'branch',
    };
}

export type SourceLine = {
    number: number | null;
    text: string;
    current: boolean;
};

/** The source lines around the line of the frame, with their numbers. */
export function sourceLines(frame: Frame): SourceLine[] {
    const lineno = typeof frame.lineno === 'number' ? frame.lineno : null;
    const at = (offset: number) => (lineno === null ? null : lineno + offset);
    const before = frame.pre_context.length;
    const lines: SourceLine[] = frame.pre_context.map((text, index) => ({
        number: at(index - before),
        text: asText(text) ?? '',
        current: false,
    }));
    const current = asText(frame.context_line);

    if (current !== null) {
        lines.push({ number: lineno, text: current, current: true });
    }

    frame.post_context.forEach((text, index) =>
        lines.push({
            number: at(index + 1),
            text: asText(text) ?? '',
            current: false,
        }),
    );

    return lines;
}

export function hasVars(
    frame: Frame,
): frame is Frame & { vars: Record<string, unknown> } {
    return frame.vars !== null && Object.keys(frame.vars).length > 0;
}

/** True or false when the SDK tells if the app caught the error. */
export function handledState(exception: ExceptionValue): boolean | null {
    const value = exception.mechanism?.handled;

    return typeof value === 'boolean' ? value : null;
}

/** True when the SDK marks the exception as a group (protocol 1.3). */
export function isExceptionGroup(exception: ExceptionValue): boolean {
    return exception.mechanism?.is_exception_group === true;
}

/**
 * The link of an exception to its parent (protocol 1.3): the attribute of
 * the parent that holds the exception, for example `__cause__` or
 * `exceptions[0]`, and the type of the parent. Null when the SDK sent no
 * source. With no `parent_id`, the parent is the exception above.
 */
export function exceptionLink(
    exceptions: ExceptionValue[],
    position: number,
): { source: string; parent: string | null } | null {
    const mechanism = exceptions[position]?.mechanism;
    const source =
        typeof mechanism?.source === 'string' ? mechanism.source : '';

    if (position === 0 || source === '') {
        return null;
    }

    const parentId = mechanism?.parent_id;
    const parent =
        typeof parentId === 'number'
            ? exceptions.find(
                  (exception) => exception.mechanism?.exception_id === parentId,
              )
            : exceptions[position - 1];

    return { source, parent: parent ? asText(parent.type) : null };
}

function exceptionTitle(exception: ExceptionValue): string {
    return (
        [asText(exception.type), asText(exception.value)]
            .filter(Boolean)
            .join(': ') || 'Exception'
    );
}

/**
 * The words before a linked exception in the copied trace. They are the
 * same as on the page: "The __cause__ of ValueError:". An exception with no
 * source gets "Caused by:".
 */
function linkPrefix(exceptions: ExceptionValue[], position: number): string {
    if (position === 0) {
        return '';
    }

    const link = exceptionLink(exceptions, position);

    return link
        ? `The ${link.source} of ${link.parent ?? 'the parent exception'}: `
        : 'Caused by: ';
}

/**
 * The plain text of the whole trace, every frame included, the most recent
 * call first. Each exception after the first starts with its link to the
 * parent exception, or with "Caused by:" when the SDK sent no source.
 */
export function traceText(exceptions: ExceptionValue[]): string {
    return exceptions
        .map((exception, index) =>
            [
                `${linkPrefix(exceptions, index)}${exceptionTitle(exception)}`,
                ...exception.frames.map(
                    (frame) =>
                        `    at ${frameFunction(frame)} (${frameLocation(frame)})`,
                ),
            ].join('\n'),
        )
        .join('\n\n');
}

/** The index of the frame that opens first: the newest app frame, else the newest. */
export function firstFrame(frames: Frame[]): number {
    return Math.max(
        0,
        frames.findIndex((frame) => frame.in_app),
    );
}

/** The key of the open state of a frame. */
export function frameKey(position: number, index: number): string {
    return `${position}:${index}`;
}

/** The key of the open state of a group of system frames. */
export function groupKey(position: number, start: number): string {
    return `${position}:group:${start}`;
}

export type FrameItem = { frame: Frame; index: number };

export type FrameRow =
    | ({ kind: 'frame' } & FrameItem)
    | { kind: 'system'; start: number; frames: FrameItem[] };

/**
 * The rows of one exception. Each run of system frames becomes one group
 * that the user can open. With `all`, or with no in-app frame, every frame
 * is a row.
 */
export function frameRows(frames: Frame[], all: boolean): FrameRow[] {
    const items = frames.map((frame, index) => ({ frame, index }));

    if (all || !frames.some((frame) => frame.in_app)) {
        return items.map((item) => ({ kind: 'frame', ...item }));
    }

    const rows: FrameRow[] = [];

    for (const item of items) {
        const last = rows.at(-1);

        if (item.frame.in_app) {
            rows.push({ kind: 'frame', ...item });
        } else if (last?.kind === 'system') {
            last.frames.push(item);
        } else {
            rows.push({ kind: 'system', start: item.index, frames: [item] });
        }
    }

    return rows;
}
