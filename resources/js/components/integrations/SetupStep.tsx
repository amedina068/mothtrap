import { Check } from 'lucide-react';
import type { ReactNode } from 'react';

import { Badge } from '@/components/ui/badge';

export type StepState = 'done' | 'next' | 'later';

const STATES = {
    done: { label: 'Done', badge: 'success' },
    next: { label: 'Next step', badge: 'info' },
    later: { label: 'Not started', badge: 'secondary' },
} as const;

/**
 * One step of a setup, as an item of an ordered list: its number, its title,
 * its state as a word, and what to do in it.
 */
export function SetupStep({
    number,
    title,
    state,
    children,
}: {
    number: number;
    title: string;
    state: StepState;
    children: ReactNode;
}) {
    const { label, badge } = STATES[state];

    return (
        <li
            aria-current={state === 'next' ? 'step' : undefined}
            className="flex flex-col gap-3"
        >
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span
                    aria-hidden
                    className="flex size-6 items-center justify-center rounded-full bg-muted font-mono text-xs text-muted-foreground"
                >
                    {state === 'done' ? (
                        <Check className="size-3.5 text-success" />
                    ) : (
                        number
                    )}
                </span>
                <h3 className="font-medium">{title}</h3>
                <Badge variant={badge} className="inset-ring-0">
                    {label}
                </Badge>
            </div>
            <div className="flex min-w-0 flex-col gap-4 sm:pl-9">
                {children}
            </div>
        </li>
    );
}
