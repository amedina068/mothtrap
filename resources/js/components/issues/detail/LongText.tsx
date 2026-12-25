import type { RefObject } from 'react';
import { useId, useLayoutEffect, useRef, useState } from 'react';

import { cn } from '@/lib/utils';

/** With no layout (a test), a text over this length counts as long. */
const LONG_CHARS = 200;

/**
 * True when the closed text is longer than its box. The width of the page
 * decides it, so the hook measures the element and follows its size. The
 * value stays the same while the text is open.
 */
export function useIsCut(
    element: RefObject<HTMLElement | null>,
    text: string,
    open: boolean,
): boolean {
    const [cut, setCut] = useState(text.length > LONG_CHARS);

    useLayoutEffect(() => {
        const node = element.current;

        if (open || !node || node.clientHeight === 0) {
            return;
        }

        const measure = () => setCut(node.scrollHeight > node.clientHeight + 1);
        measure();
        const observer = new ResizeObserver(measure);
        observer.observe(node);

        return () => observer.disconnect();
    }, [element, text, open]);

    return cut;
}

/** The button that opens and closes a long text. */
export function ShowAll({
    name,
    open,
    controls,
    onToggle,
}: {
    /** For the button: "Show the full message". */
    name: string;
    open: boolean;
    controls: string;
    onToggle: () => void;
}) {
    return (
        <button
            type="button"
            aria-expanded={open}
            aria-controls={controls}
            onClick={onToggle}
            className="rounded-sm text-sm font-medium text-foreground underline underline-offset-4 focus-ring pointer-coarse:min-h-11"
        >
            {open ? `Show less of the ${name}` : `Show the full ${name}`}
        </button>
    );
}

/**
 * A text of an event. A long text shows its first 4 lines, so that the
 * stack trace stays on the first screen, and a button shows all of it.
 */
export function LongText({
    text,
    name,
    className,
}: {
    text: string;
    name: string;
    className?: string;
}) {
    const id = useId();
    const [open, setOpen] = useState(false);
    const box = useRef<HTMLParagraphElement>(null);
    const cut = useIsCut(box, text, open);

    return (
        <div className="flex min-w-0 flex-col items-start gap-1">
            <p
                ref={box}
                id={id}
                className={cn(
                    'max-w-full min-w-0 break-words whitespace-pre-wrap',
                    !open && 'line-clamp-4',
                    className,
                )}
            >
                {text}
            </p>
            {cut && (
                <ShowAll
                    name={name}
                    open={open}
                    controls={id}
                    onToggle={() => setOpen(!open)}
                />
            )}
        </div>
    );
}
