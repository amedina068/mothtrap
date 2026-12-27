/** The names that Mothtrap gives to the two keys of a new project. */
const DEFAULT_NAMES = ['Server key', 'Browser key'];

/**
 * The name of a key inside a sentence: "server key" for a key with its
 * first name, else "key Web". The word "key" then shows one time.
 */
export function keyPhrase(name: string): string {
    return DEFAULT_NAMES.includes(name) ? name.toLowerCase() : `key ${name}`;
}
