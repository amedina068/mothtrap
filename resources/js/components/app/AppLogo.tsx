import { cn } from '@/lib/utils';

/**
 * The rustybar mark: three bars, like the lines of a stack trace. It has
 * the color of its text, so the parent sets the color.
 */
export function AppLogoMark({ className }: { className?: string }) {
    return (
        <svg
            viewBox="0 0 32 32"
            aria-hidden="true"
            focusable="false"
            className={className}
            fill="currentColor"
        >
            <rect x="7" y="8" width="18" height="4" rx="2" />
            <rect x="11" y="14" width="11" height="4" rx="2" />
            <rect x="7" y="20" width="15" height="4" rx="2" />
        </svg>
    );
}

/** The mark in a tile of the accent color, and the wordmark. */
export default function AppLogo({ className }: { className?: string }) {
    return (
        <span className={cn('flex min-w-0 items-center gap-2', className)}>
            <span className="flex size-8 shrink-0 items-center justify-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground shadow-xs">
                <AppLogoMark className="size-6" />
            </span>
            <span className="truncate text-base font-semibold tracking-tight text-foreground">
                rustybar
            </span>
        </span>
    );
}
