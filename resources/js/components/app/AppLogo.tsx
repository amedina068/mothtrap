import { cn } from '@/lib/utils';

/**
 * The Mothtrap mark: a moth with curly-brace wings, a head, a body and
 * two antennae. It has the color of its text, so the parent sets the
 * color. `.github/brand/` has the same shapes as SVG files.
 */
function AppLogoMark({ className }: { className?: string }) {
    return (
        <svg
            viewBox="0 0 32 32"
            aria-hidden="true"
            focusable="false"
            className={className}
            fill="currentColor"
        >
            <path
                d="M12.4 11.2 10.5 11.6Q8.2 12.1 8.2 14.3V14.9L4.9 16.9 8.2 18.9V19.5Q8.2 21.7 10.5 22.2L12.4 22.6M19.6 11.2 21.5 11.6Q23.8 12.1 23.8 14.3V14.9L27.1 16.9 23.8 18.9V19.5Q23.8 21.7 21.5 22.2L19.6 22.6"
                fill="none"
                stroke="currentColor"
                strokeWidth="3.4"
                strokeLinejoin="round"
            />
            <circle cx="16" cy="11.8" r="1.8" />
            <path d="M16 13.1C17.7 13.7 18.4 15.4 18.3 17.3 18.2 19.4 17 22.2 16 23.7 15 22.2 13.8 19.4 13.7 17.3 13.6 15.4 14.3 13.7 16 13.1Z" />
            <path
                d="M14.6 9.1 13.4 7.9M17.4 9.1 18.6 7.9"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.4"
                strokeLinecap="round"
            />
        </svg>
    );
}

/** The mark in a tile of the accent color, and the wordmark. */
export default function AppLogo({ className }: { className?: string }) {
    return (
        <span className={cn('flex min-w-0 items-center gap-2', className)}>
            <span className="flex size-8 shrink-0 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground shadow-xs">
                <AppLogoMark className="size-7" />
            </span>
            <span className="truncate text-base font-semibold tracking-tight text-foreground">
                Mothtrap
            </span>
        </span>
    );
}
