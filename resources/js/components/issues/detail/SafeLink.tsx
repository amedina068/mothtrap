import { cn } from '@/lib/utils';

/** The URL when it is an absolute `http` or `https` URL, else null. */
export function safeUrl(value: unknown): string | null {
    if (typeof value !== 'string' || value.trim() === '') {
        return null;
    }

    try {
        const url = new URL(value.trim());

        return url.protocol === 'http:' || url.protocol === 'https:'
            ? url.href
            : null;
    } catch {
        return null;
    }
}

type SafeLinkProps = {
    /** A URL from event data. Any type can come from an SDK. */
    href: unknown;
    className?: string;
};

/**
 * A link from event data. Only an `http` or `https` URL is a link, and it
 * opens in a new tab with no opener and no referrer. Any other value, for
 * example a `javascript:` URL, shows as plain text.
 */
export function SafeLink({ href, className }: SafeLinkProps) {
    const text = typeof href === 'string' ? href : JSON.stringify(href);
    const url = safeUrl(href);

    if (url === null) {
        return (
            <span className={cn('font-mono break-all', className)}>{text}</span>
        );
    }

    return (
        <a
            href={url}
            target="_blank"
            rel="noopener noreferrer"
            className={cn(
                'rounded-sm font-mono break-all text-foreground underline underline-offset-2 focus-ring',
                className,
            )}
        >
            {text}
        </a>
    );
}
