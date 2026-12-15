import { MAIN_ID } from '@/lib/nav';

/**
 * The first Tab stop of the shell. It moves the focus to the main landmark
 * without a change to the URL. It stays above the viewport until it has the
 * focus. It does not use `sr-only`, because `not-sr-only` removes the padding.
 */
export default function SkipLink() {
    return (
        <a
            href={`#${MAIN_ID}`}
            onClick={(event) => {
                event.preventDefault();
                document.getElementById(MAIN_ID)?.focus();
            }}
            className="fixed top-3 left-3 z-50 inline-flex h-10 -translate-y-20 items-center rounded-md bg-popover px-4 text-sm font-medium text-popover-foreground shadow-lg ring-1 ring-edge focus-ring focus:translate-y-0"
        >
            Skip to main content
        </a>
    );
}
