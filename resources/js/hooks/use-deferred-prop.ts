import { usePage } from '@inertiajs/react';
import { useState } from 'react';

type DeferredProp<T> = {
    /** The newest value that loaded. Undefined until the first load. */
    value: T | undefined;
    /** True when the server could not load the prop. */
    failed: boolean;
};

/**
 * The last known value of a deferred prop. The answer to a mutation has no
 * deferred props, so for a moment `<Deferred>` shows its fallback and
 * removes its children. A part with a state of its own, for example a
 * dialog with typed text, uses this hook and stays on the page.
 */
export function useDeferredProp<T>(
    name: string,
    current: T | undefined,
): DeferredProp<T> {
    const [known, setKnown] = useState(current);
    const { rescuedProps } = usePage();

    if (current !== undefined && current !== known) {
        setKnown(current);
    }

    return {
        value: current === undefined ? known : current,
        failed: rescuedProps?.includes(name) ?? false,
    };
}
