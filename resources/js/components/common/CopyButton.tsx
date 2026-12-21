import { Check, Copy } from 'lucide-react';
import { useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

/** Copies the value. Returns false when the browser refused the copy. */
async function copyText(value: string): Promise<boolean> {
    try {
        await navigator.clipboard.writeText(value);

        return true;
    } catch {
        // Plain HTTP has no clipboard API. A hidden text field works there.
        const field = document.createElement('textarea');
        field.value = value;
        field.setAttribute('readonly', '');
        field.className = 'fixed opacity-0';
        document.body.appendChild(field);
        field.select();
        const copied = document.execCommand('copy');
        field.remove();

        return copied;
    }
}

type CopyButtonProps = {
    value: string;
    /** A verb and an object, for example "Copy the browser key". */
    label?: string;
    /** Show the label next to the icon, for an action that people look for. */
    showLabel?: boolean;
};

export function CopyButton({
    value,
    label = 'Copy',
    showLabel = false,
}: CopyButtonProps) {
    const [result, setResult] = useState<'copied' | 'failed' | null>(null);

    useEffect(() => {
        if (result === null) {
            return;
        }

        const timer = setTimeout(() => setResult(null), 1500);

        return () => clearTimeout(timer);
    }, [result]);

    return (
        <>
            <Button
                variant={showLabel ? 'outline' : 'ghost'}
                size={showLabel ? 'sm' : 'icon-sm'}
                aria-label={showLabel ? undefined : label}
                title={showLabel ? undefined : label}
                className={
                    showLabel
                        ? 'pointer-coarse:h-11'
                        : 'text-muted-foreground hover:text-foreground'
                }
                onClick={async () => {
                    setResult((await copyText(value)) ? 'copied' : 'failed');
                }}
            >
                {result === 'copied' ? (
                    <Check className="text-success" />
                ) : (
                    <Copy />
                )}
                {showLabel && label}
            </Button>
            <span role="status" className="sr-only">
                {result === 'copied'
                    ? 'Copied'
                    : result === 'failed'
                      ? 'The copy failed. Select the text and copy it.'
                      : ''}
            </span>
        </>
    );
}

type CopyFieldProps = CopyButtonProps & { muted?: boolean };

/** A value in a monospace field with its copy button. */
export function CopyField({ value, label, muted = false }: CopyFieldProps) {
    return (
        <div className="flex min-w-0 items-center gap-1 rounded-md bg-muted py-0.5 pr-0.5 pl-2.5">
            <code
                title={value}
                className={cn(
                    'min-w-0 flex-1 truncate font-mono text-[0.8125rem]',
                    muted ? 'text-muted-foreground' : 'text-foreground',
                )}
            >
                {value}
            </code>
            <CopyButton value={value} label={label} />
        </div>
    );
}
