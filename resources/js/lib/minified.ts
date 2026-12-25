import type { Frame } from '@/types/issues';

/** A column that no person writes: the file has its code in a few lines. */
const LONG_LINE = 200;
/** `app-3f9c2a1b.js`: the name has the hash of a build. */
const HASHED = /[-._](?=[\w-]*\d)[\w-]{8,}\.[cm]?js$/;

function script(frame: Frame): string | null {
    const file = (frame.filename ?? frame.abs_path)?.split(/[?#]/)[0];

    return file && /\.[cm]?js$/.test(file) ? file : null;
}

/**
 * True for a frame that points into a minified file, so its line and its
 * function say nothing. A frame that a source map changed has the name of
 * the original file and its code, so it is not minified.
 */
export function isMinified(frame: Frame): boolean {
    const file = script(frame);

    return (
        file !== null &&
        frame.context_line === null &&
        frame.lineno !== null &&
        frame.colno !== null &&
        (frame.colno > LONG_LINE ||
            file.endsWith('.min.js') ||
            HASHED.test(file))
    );
}

/** The text of an event in single quotes, so that a shell only reads it. */
function quote(text: string): string {
    return `'${text.replaceAll("'", `'\\''`)}'`;
}

function isOneLine(text: string): boolean {
    return !/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/.test(text);
}

/** `https://shop.example.com/build/assets/app.js` gives `~/build/assets/`. */
function urlPrefix(frame: Frame): string {
    const path = (script(frame) ?? '')
        .replace(/^[a-z][a-z+.-]*:\/\/[^/]*/i, '')
        .replace(/^\/+/, '');
    const folder = path.slice(0, path.lastIndexOf('/') + 1);

    return isOneLine(folder) ? `~/${folder}` : '~/';
}

/** The folder in the command. It is the folder of the README. */
export const BUILD_FOLDER = 'public/build/assets';

/**
 * The command of the client CLI that uploads the source maps of the build,
 * with the release of the event and the folder of the file, as the README
 * shows it ("Upload source maps"). The two values come from the event, so
 * they are in quotes, and a value with a control character is left out.
 */
export function uploadCommand(
    frame: Frame,
    release: string | null,
    projectId: number,
): string {
    const version =
        release && isOneLine(release)
            ? quote(release)
            : '"$(git rev-parse HEAD)"';

    return `mothtrap sourcemaps upload ${BUILD_FOLDER} --release ${version} --url-prefix ${quote(urlPrefix(frame))} --project ${projectId}`;
}
