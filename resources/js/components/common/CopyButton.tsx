import { Check, Copy } from 'lucide-react';
import { useEffect, useState } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

async function copyText(value: string): Promise<void> {
    try {
        await navigator.clipboard.writeText(value);
    } catch {
        // Plain HTTP has no clipboard API. A hidden text field works there.
        const field = document.createElement('textarea');
        field.value = value;
        field.setAttribute('readonly', '');
        field.className = 'fixed opacity-0';
        document.body.appendChild(field);
        field.select();
        document.execCommand('copy');
        field.remove();
    }
}

type CopyButtonProps = {
    value: string;
    /** A verb and an object, for example "Copy the DSN". */
    label?: string;
};

export function CopyButton({ value, label = 'Copy' }: CopyButtonProps) {
    const [copied, setCopied] = useState(false);

    useEffect(() => {
        if (!copied) {
            return;
        }

        const timer = setTimeout(() => setCopied(false), 1500);

        return () => clearTimeout(timer);
    }, [copied]);

    return (
        <>
            <Button
                variant="ghost"
                size="icon-sm"
                aria-label={label}
                title={label}
                className="text-muted-foreground hover:text-foreground"
                onClick={async () => {
                    await copyText(value);
                    setCopied(true);
                }}
            >
                {copied ? <Check className="text-success" /> : <Copy />}
            </Button>
            <span role="status" className="sr-only">
                {copied ? 'Copied' : ''}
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
