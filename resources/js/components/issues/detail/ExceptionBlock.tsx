import { ChevronRight } from 'lucide-react';
import type { ReactNode } from 'react';

import { LongText } from '@/components/issues/detail/LongText';
import { StackFrame } from '@/components/issues/detail/StackFrame';
import { Badge } from '@/components/ui/badge';
import {
    Tooltip,
    TooltipContent,
    TooltipProvider,
    TooltipTrigger,
} from '@/components/ui/tooltip';
import { asText } from '@/lib/format';
import {
    firstFrame,
    frameKey,
    frameRows,
    groupKey,
    handledState,
    isExceptionGroup,
} from '@/lib/stack-trace';
import { cn } from '@/lib/utils';
import type { ExceptionValue, Frame } from '@/types/issues';

/** One word. The tooltip says what it means. */
function Handled({ exception }: { exception: ExceptionValue }) {
    const handled = handledState(exception);

    if (handled === null) {
        return null;
    }

    return (
        <TooltipProvider delayDuration={300}>
            <Tooltip>
                <TooltipTrigger asChild>
                    <Badge
                        variant={handled ? 'outline' : 'destructive'}
                        className={handled ? undefined : 'inset-ring-0'}
                        // The tooltip opens on focus, so the badge is a tab stop.
                        tabIndex={0}
                    >
                        {handled ? 'Handled' : 'Unhandled'}
                    </Badge>
                </TooltipTrigger>
                <TooltipContent className="max-w-64">
                    {handled
                        ? 'The app caught this error and reported it.'
                        : 'The app did not catch this error. It can stop a request or a job.'}
                </TooltipContent>
            </Tooltip>
        </TooltipProvider>
    );
}

type SystemFrameGroupProps = {
    count: number;
    open: boolean;
    onToggle: () => void;
};

/** The button that opens or closes one run of system frames. */
function SystemFrameGroup({ count, open, onToggle }: SystemFrameGroupProps) {
    return (
        <li className="bg-muted/40">
            <button
                type="button"
                aria-expanded={open}
                onClick={onToggle}
                className="flex w-full items-center gap-2 px-3 py-2 text-left text-sm text-muted-foreground focus-ring-inset transition-colors hover:bg-accent hover:text-foreground pointer-coarse:min-h-11"
            >
                <ChevronRight
                    aria-hidden
                    className={cn(
                        'size-4 shrink-0 transition-transform',
                        open && 'rotate-90',
                    )}
                />
                {`${open ? 'Hide' : 'Show'} ${count} system ${count === 1 ? 'frame' : 'frames'}`}
            </button>
        </li>
    );
}

type ExceptionBlockProps = {
    exception: ExceptionValue;
    /** 0 for the raised exception, then 1, 2 for its causes. */
    position: number;
    /** The link to the parent exception, when the SDK sent its source. */
    link: { source: string; parent: string | null } | null;
    /** Show every frame, with no groups. */
    all: boolean;
    /** The frames and groups that the user opened or closed. */
    toggled: Record<string, boolean>;
    toggle: (key: string, open: boolean) => void;
    /** The title of the page. A value that is the same text does not show. */
    heading?: string;
    /** A note under the newest app frame. */
    hint?: ReactNode;
};

/**
 * One exception: its type, the Handled note, its value and its frames.
 * Each run of system frames is one group that the user can open.
 */
export function ExceptionBlock({
    exception,
    position,
    link,
    all,
    toggled,
    toggle,
    heading,
    hint,
}: ExceptionBlockProps) {
    const type = asText(exception.type);
    const value = asText(exception.value);
    // The newest app frame of the raised exception opens first. The hint
    // shows under the newest app frame of its own exception.
    const newest = firstFrame(exception.frames);
    const first = position === 0 ? newest : -1;
    const frame = (index: number, item: Frame) => {
        const key = frameKey(position, index);
        const open = toggled[key] ?? index === first;

        return (
            <StackFrame
                key={key}
                frame={item}
                open={open}
                onToggle={() => toggle(key, !open)}
                note={index === newest && hint}
            />
        );
    };

    return (
        <div className="flex min-w-0 flex-col gap-3">
            {position > 0 &&
                (link ? (
                    <p className="text-sm break-all text-muted-foreground">
                        {'The '}
                        <code className="font-mono">{link.source}</code>
                        {` of ${link.parent ?? 'the parent exception'}:`}
                    </p>
                ) : (
                    <p className="text-sm text-muted-foreground">
                        The exception above was caused by:
                    </p>
                ))}
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                {type && (
                    <h3 className="min-w-0 font-mono text-[0.8125rem] font-semibold break-all text-foreground">
                        {type}
                    </h3>
                )}
                {isExceptionGroup(exception) && (
                    <Badge variant="secondary" className="text-foreground">
                        Exception group
                    </Badge>
                )}
                <Handled exception={exception} />
            </div>
            {value && value !== heading && (
                <LongText
                    text={value}
                    name="message"
                    className="text-body sm:text-sm"
                />
            )}
            {exception.frames.length === 0 && (
                <p className="text-sm text-muted-foreground">
                    The SDK sent no frames for this exception.
                </p>
            )}
            {exception.frames.length > 0 && (
                <ol className="flex min-w-0 flex-col divide-y divide-border overflow-hidden rounded-lg ring-1 ring-edge">
                    {frameRows(exception.frames, all).flatMap((row) => {
                        if (row.kind === 'frame') {
                            return [frame(row.index, row.frame)];
                        }

                        const key = groupKey(position, row.start);
                        const open = toggled[key] ?? false;

                        return [
                            <SystemFrameGroup
                                key={key}
                                count={row.frames.length}
                                open={open}
                                onToggle={() => toggle(key, !open)}
                            />,
                            ...(open
                                ? row.frames.map((item) =>
                                      frame(item.index, item.frame),
                                  )
                                : []),
                        ];
                    })}
                </ol>
            )}
        </div>
    );
}
