import { usePage } from '@inertiajs/react';
import { ChevronRight } from 'lucide-react';
import { type ReactNode, useLayoutEffect, useRef } from 'react';

type AdvancedProps = {
    /** The id of the h2. With no id, the title is plain text. */
    id?: string;
    /** The present values, so a closed part hides no setting that is on. */
    summary: ReactNode;
    /** True when a field inside has an error. The part then opens. */
    hasError?: boolean;
    children: ReactNode;
};

/**
 * The settings that most teams never change, in a closed part. It is a
 * native `details`, so "Find in page" also opens it. A link to a field
 * inside, for example `/projects/1/settings#issue-limit`, opens it too.
 */
export function Advanced({
    id,
    summary,
    hasError = false,
    children,
}: AdvancedProps) {
    const details = useRef<HTMLDetailsElement>(null);
    const target = usePage().url.split('#')[1];

    // React does not control `open`. The layout sets it before
    // use-focus-main moves the focus to the field.
    useLayoutEffect(() => {
        const node = details.current;
        const linked = target ? document.getElementById(target) : null;

        if (node && (hasError || (linked && node.contains(linked)))) {
            node.open = true;
        }
    }, [hasError, target]);

    return (
        <details ref={details} className="group/advanced">
            <summary className="flex min-h-10 cursor-pointer list-none items-start gap-2 rounded-sm py-1 focus-ring [&::-webkit-details-marker]:hidden">
                <ChevronRight
                    aria-hidden
                    className="mt-1 size-4 shrink-0 text-muted-foreground transition-transform group-open/advanced:rotate-90 motion-reduce:transition-none"
                />
                <span className="flex min-w-0 flex-col gap-1">
                    {id ? (
                        <h2 id={id} className="text-base font-semibold">
                            Advanced
                        </h2>
                    ) : (
                        <span className="text-sm font-medium text-foreground">
                            Advanced
                        </span>
                    )}
                    <span className="text-muted-foreground sm:text-sm">
                        {summary}
                    </span>
                </span>
            </summary>
            <div className="pt-6">{children}</div>
        </details>
    );
}
