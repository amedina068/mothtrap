import type { ReactNode } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { cn } from '@/lib/utils';

type CodeBlockProps = {
    code: string;
    language?: string;
    /** The name of the block, for example "Test command". */
    label: string;
    /**
     * The copy button label, for example "Copy the test command". With no
     * label, the block has no copy button.
     */
    copyLabel?: string;
    /** A button in place of the copy button, for a code that is not ready. */
    action?: ReactNode;
    className?: string;
};

/**
 * A code snippet as text, with a copy button. A long line scrolls inside
 * the block, and the block is a tab stop, so a keyboard can scroll it.
 */
export function CodeBlock({
    code,
    language = 'text',
    label,
    copyLabel,
    action,
    className,
}: CodeBlockProps) {
    return (
        <div className={cn('min-w-0 rounded-lg bg-muted', className)}>
            <div
                className={cn(
                    'flex min-h-9 items-center justify-between gap-2 pl-3',
                    copyLabel ? 'py-0.5 pr-0.5' : 'py-2 pr-2',
                )}
            >
                <span className="font-mono text-xs text-muted-foreground">
                    {language}
                </span>
                {copyLabel ? (
                    <CopyButton value={code} label={copyLabel} />
                ) : (
                    action
                )}
            </div>
            <pre
                role="group"
                aria-label={label}
                // A keyboard user scrolls a long line with the arrow keys.
                // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
                tabIndex={0}
                className="overflow-x-auto rounded-b-lg px-3 pt-1 pb-3 font-mono text-[0.8125rem] leading-relaxed text-foreground focus-ring-inset outline-none"
            >
                <code>{code}</code>
            </pre>
        </div>
    );
}
