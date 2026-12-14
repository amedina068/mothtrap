import { ChevronRight } from 'lucide-react';

import { KeyValueTable } from '@/components/common/KeyValueTable';
import { Badge } from '@/components/ui/badge';
import type { SourceLine } from '@/lib/stack-trace';
import {
    frameFunction,
    frameLocation,
    hasVars,
    sourceLabel,
    sourceLines,
} from '@/lib/stack-trace';
import { cn } from '@/lib/utils';
import type { Frame } from '@/types/issues';

type StackFrameProps = {
    frame: Frame;
    open: boolean;
    onToggle: () => void;
};

/** The code lines of the frame. They scroll inside their own box. */
function Source({ lines, label }: { lines: SourceLine[]; label: string }) {
    return (
        // The box scrolls, so it takes the focus for the keyboard
        // (QA-a11y-5). It is `relative` because it holds sr-only text (B-038).
        <div
            role="figure"
            // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
            tabIndex={0}
            aria-label={label}
            className="relative overflow-x-auto py-2 font-mono text-[0.8125rem] leading-5 focus-ring-inset"
        >
            {lines.map((line, index) => (
                <div
                    key={index}
                    className={cn(
                        'grid w-max min-w-full grid-cols-[3.5rem_1fr] pr-4',
                        line.current
                            ? 'bg-destructive/10 text-foreground'
                            : 'text-muted-foreground',
                    )}
                >
                    <span
                        className={cn(
                            'border-r-2 pr-3 text-right select-none',
                            line.current
                                ? 'border-destructive font-semibold text-destructive'
                                : 'border-transparent',
                        )}
                    >
                        {line.number ?? ''}
                    </span>
                    <span className="pl-3 whitespace-pre">
                        {line.current && (
                            <span className="sr-only">Error line: </span>
                        )}
                        {line.text || ' '}
                    </span>
                </div>
            ))}
        </div>
    );
}

/**
 * One frame: the function and the location. A frame with source lines or
 * local variables is a button that opens them. All of it is SDK data, so
 * it renders as text.
 */
export function StackFrame({ frame, open, onToggle }: StackFrameProps) {
    const lines = sourceLines(frame);
    const vars = hasVars(frame);
    const detail = lines.length > 0 || vars;
    // The {' '} spaces do not show in the flex row. They keep the parts
    // of the accessible name apart: "run app/Jobs/Sync.php:42 App".
    const summary = (
        <>
            <ChevronRight
                aria-hidden
                className={cn(
                    'mt-0.5 size-4 shrink-0 text-muted-foreground transition-transform',
                    !detail && 'invisible',
                    detail && open && 'rotate-90',
                )}
            />
            <span className="flex min-w-0 flex-1 flex-col">
                <span
                    className={cn(
                        'font-mono text-[0.8125rem] break-all',
                        frame.in_app
                            ? 'font-semibold text-foreground'
                            : 'text-muted-foreground',
                    )}
                >
                    {frameFunction(frame)}
                </span>{' '}
                <span className="font-mono text-xs break-all text-muted-foreground">
                    {frameLocation(frame)}
                </span>
            </span>{' '}
            {frame.in_app && <Badge variant="outline">App</Badge>}
        </>
    );
    const row = cn(
        'flex w-full items-start gap-2 px-3 py-2 text-left',
        !frame.in_app && 'bg-muted/40',
    );

    return (
        <li className="min-w-0">
            {detail ? (
                <button
                    type="button"
                    aria-expanded={open}
                    onClick={onToggle}
                    className={cn(
                        row,
                        'focus-ring-inset transition-colors hover:bg-accent pointer-coarse:min-h-11',
                    )}
                >
                    {summary}
                </button>
            ) : (
                <div className={row}>{summary}</div>
            )}
            {detail && open && (
                <div className="border-t border-border bg-muted/40">
                    {lines.length > 0 && (
                        <Source lines={lines} label={sourceLabel(frame)} />
                    )}
                    {vars && (
                        <div className="flex flex-col gap-1 border-t border-border px-3 py-2">
                            <p className="text-xs font-medium text-muted-foreground">
                                Local variables
                            </p>
                            <KeyValueTable data={frame.vars} />
                        </div>
                    )}
                </div>
            )}
        </li>
    );
}
