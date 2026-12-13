import { MAIN_ID } from '@/hooks/useFocusMain';

/**
 * The first Tab stop of the shell. It shows only when it has the focus, and
 * it moves the focus to the main landmark without a change to the URL.
 */
export default function SkipLink() {
    return (
        <a
            href={`#${MAIN_ID}`}
            onClick={(event) => {
                event.preventDefault();
                document.getElementById(MAIN_ID)?.focus();
            }}
            className="sr-only rounded-md bg-popover px-4 py-2.5 text-sm font-medium text-popover-foreground shadow-lg ring-1 ring-edge focus-ring focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-50"
        >
            Skip to main content
        </a>
    );
}
