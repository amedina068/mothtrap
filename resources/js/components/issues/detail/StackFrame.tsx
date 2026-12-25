import { ChevronRight, ExternalLink } from 'lucide-react';
import type { ReactNode } from 'react';
import { Fragment, useId } from 'react';

import { KeyValueTable } from '@/components/common/KeyValueTable';
import { Badge } from '@/components/ui/badge';
import {
    Tooltip,
    TooltipContent,
    TooltipProvider,
    TooltipTrigger,
} from '@/components/ui/tooltip';
import type { SourceLine } from '@/lib/stack-trace';
import {
    frameFunction,
    frameLocation,
    hasVars,
    sourceLabel,
    sourceLines,
    sourceLink,
} from '@/lib/stack-trace';
import { cn } from '@/lib/utils';
import type { Frame } from '@/types/issues';

type StackFrameProps = {
    frame: Frame;
    open: boolean;
    onToggle: () => void;
    /** A note under the row, for example why the frame has no code. */
    note?: ReactNode;
};

const BRANCH_NOTE =
    'This link opens the default branch, not the commit of the release. The line can be different.';

/**
 * The link to the file on GitHub. The frame row is a button, and a link
 * cannot be inside a button, so the link is next to the row. A branch link
 * shows "Branch" and a note, because its line can be different.
 */
function SourceLinkButton({ frame }: { frame: Frame }) {
    const noteId = useId();
    const link = sourceLink(frame);

    if (link === null) {
        return null;
    }

    const anchor = (
        <a
            href={link.url}
            target="_blank"
            rel="noopener noreferrer"
            aria-label={link.label}
            aria-describedby={link.branch ? noteId : undefined}
            className="inline-flex min-h-8 min-w-8 items-center justify-center gap-1 rounded-md px-1.5 text-xs text-muted-foreground focus-ring transition-colors hover:bg-accent hover:text-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        >
            {link.branch && <span aria-hidden>Branch</span>}
            <ExternalLink aria-hidden className="size-4" />
        </a>
    );

    return (
        <div className="relative flex shrink-0 items-start py-1.5 pr-2">
            {link.branch && (
                <span id={noteId} className="sr-only">
                    {BRANCH_NOTE}
                </span>
            )}
            {link.branch ? (
                <TooltipProvider delayDuration={300}>
                    <Tooltip>
                        <TooltipTrigger asChild>{anchor}</TooltipTrigger>
                        <TooltipContent className="max-w-64">
                            {BRANCH_NOTE}
                        </TooltipContent>
                    </Tooltip>
                </TooltipProvider>
            ) : (
                anchor
            )}
        </div>
    );
}

/** A line of generated code can have 1,024 characters. It does not wrap. */
const MAX_WRAP_CHARS = 500;
/** The width of a tab in the style of the app. */
const TAB = 4;
const ARROW = /^\??->/;

/**
 * The error line on more than one row. A row breaks at a space or a sign
 * first, and inside a word only when there is no other way. The next rows
 * have a deeper indent than the first one, so they do not look like code
 * lines. A `<wbr>` adds no character to a copy of the line.
 */
function ErrorLine({ text }: { text: string }) {
    const indent = /^\s*/.exec(text)?.[0] ?? '';
    // A whole number of tabs keeps the first row in line with its neighbors.
    const hanging = indent.includes('\t')
        ? TAB * Math.min(indent.split('\t').length, 4)
        : Math.min(indent.length, 12) + 2;

    return (
        <span
            className="pr-4 [overflow-wrap:anywhere] whitespace-pre-wrap"
            style={{
                paddingLeft: `calc(0.75rem + ${hanging}ch)`,
                textIndent: `-${hanging}ch`,
            }}
        >
            <span className="sr-only">Error line: </span>
            {text
                .split(/(?<=[,({[])|(?=::|\?->|(?<!\?)->|\.(?=\w))/)
                .map((part, index) => {
                    const arrow = ARROW.exec(part)?.[0];

                    return (
                        <Fragment key={index}>
                            {index > 0 && <wbr />}
                            {/* A browser can break after the hyphen of an arrow. */}
                            {arrow && (
                                <span className="whitespace-nowrap">
                                    {arrow}
                                </span>
                            )}
                            {part.slice(arrow?.length ?? 0)}
                        </Fragment>
                    );
                })}
        </span>
    );
}

/**
 * The code lines of the frame. The error line wraps, so all of it shows. The
 * other lines scroll inside their own box, and the error line stays in view.
 */
function Source({ lines, label }: { lines: SourceLine[]; label: string }) {
    return (
        // The box scrolls, so it takes the focus for the keyboard
        // (QA-a11y-5). It is `relative` because it holds sr-only text (B-038).
        <div
            role="figure"
            // eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex
            tabIndex={0}
            aria-label={label}
            className="@container relative overflow-x-auto py-2 font-mono text-[0.8125rem] leading-5 focus-ring-inset"
        >
            <div className="w-max min-w-full">
                {lines.map((line, index) => {
                    const wraps =
                        line.current && line.text.length <= MAX_WRAP_CHARS;

                    return (
                        <div
                            key={index}
                            className={cn(
                                'grid',
                                wraps
                                    ? 'sticky left-0 w-[100cqw] grid-cols-[3.5rem_minmax(0,1fr)]'
                                    : 'min-w-full grid-cols-[3.5rem_1fr] pr-4',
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
                            {wraps ? (
                                <ErrorLine text={line.text || ' '} />
                            ) : (
                                <span className="pl-3 whitespace-pre">
                                    {line.current && (
                                        <span className="sr-only">
                                            Error line:{' '}
                                        </span>
                                    )}
                                    {line.text || ' '}
                                </span>
                            )}
                        </div>
                    );
                })}
            </div>
        </div>
    );
}

/**
 * One frame: the function and the location. A frame with source lines or
 * local variables is a button that opens them. All of it is SDK data, so
 * it renders as text.
 */
export function StackFrame({ frame, open, onToggle, note }: StackFrameProps) {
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
            {frame.in_app && (
                <Badge variant="secondary" className="text-foreground">
                    App
                </Badge>
            )}
        </>
    );
    const row = cn(
        'flex w-full min-w-0 flex-1 items-start gap-2 px-3 py-2 text-left',
        !frame.in_app && 'bg-muted/40',
    );

    return (
        <li className="min-w-0">
            <div className="flex min-w-0 items-stretch">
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
                <SourceLinkButton frame={frame} />
            </div>
            {note && (
                <div className="border-t border-border bg-muted/40 p-3">
                    {note}
                </div>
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
