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

/**
 * The characters that mean nothing to sh, PowerShell and cmd. Anyone can send
 * an event, and a person pastes the command, so no other character is safe.
 */
const SAFE = /^[A-Za-z0-9._@+~/-]{1,200}$/;

/** The value in double quotes, or the placeholder for a value that is not safe. */
function argument(value: string, placeholder: string): string {
    const safe =
        SAFE.test(value) && !value.startsWith('-') && !value.includes('..');

    // The quotes stop `~` in sh and `@` in PowerShell.
    return `"${safe ? value : placeholder}"`;
}

/** `https://shop.example.com/build/assets/app.js` gives `~/build/assets/`. */
function urlPrefix(frame: Frame): string {
    const path = (script(frame) ?? '')
        .replace(/^[a-z][a-z+.-]*:\/\/[^/]*/i, '')
        .replace(/^\/+/, '');

    return `~/${path.slice(0, path.lastIndexOf('/') + 1)}`;
}

/** The folder in the command. It is the folder of the README. */
export const BUILD_FOLDER = 'public/build/assets';

/**
 * The command of the client CLI that uploads the source maps of the build,
 * with the release of the event and the folder of the file, as the README
 * shows it ("Upload source maps").
 */
export function uploadCommand(
    frame: Frame,
    release: string | null,
    projectId: number,
): string {
    return [
        `mothtrap sourcemaps upload ${BUILD_FOLDER}`,
        `--release ${argument(release ?? '', 'YOUR_RELEASE')}`,
        `--url-prefix ${argument(urlPrefix(frame), '~/YOUR_FOLDER/')}`,
        `--project ${projectId}`,
    ].join(' ');
}
