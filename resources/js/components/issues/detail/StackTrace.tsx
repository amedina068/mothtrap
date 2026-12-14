import { ChevronRight } from 'lucide-react';
import { useState } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { StackFrame } from '@/components/issues/detail/StackFrame';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { asText, frameRows, handledState, traceText } from '@/lib/stack-trace';
import { cn } from '@/lib/utils';
import type { ExceptionValue } from '@/types/issues';

function Handled({ exception }: { exception: ExceptionValue }) {
    const handled = handledState(exception);

    if (handled === null) {
        return null;
    }

    return (
        <>
            <Badge variant={handled ? 'outline' : 'destructive'}>
                {handled ? 'Handled' : 'Unhandled'}
            </Badge>
            <span className="text-sm text-muted-foreground">
                {handled
                    ? 'The app caught this error and reported it.'
                    : 'The app did not catch this error. It can stop a request or a job.'}
            </span>
        </>
    );
}

type TraceState = {
    all: boolean;
    /** The frames and groups that the user opened or closed. */
    toggled: Record<string, boolean>;
};

type ExceptionProps = {
    exception: ExceptionValue;
    position: number;
    state: TraceState;
    toggle: (key: string, open: boolean) => void;
};

function Exception({ exception, position, state, toggle }: ExceptionProps) {
    const type = asText(exception.type);
    const value = asText(exception.value);
    // The newest app frame of the raised exception opens first.
    const first =
        position === 0
            ? Math.max(
                  0,
                  exception.frames.findIndex((frame) => frame.in_app),
              )
            : -1;
    const isOpen = (key: string, fallback: boolean) =>
        state.toggled[key] ?? fallback;
    const frame = (index: number, item: ExceptionValue['frames'][number]) => {
        const key = `${position}:${index}`;
        const open = isOpen(key, index === first);

        return (
            <StackFrame
                key={key}
                frame={item}
                open={open}
                onToggle={() => toggle(key, !open)}
            />
        );
    };

    return (
        <div className="flex min-w-0 flex-col gap-3">
            {position > 0 && (
                <p className="text-sm text-muted-foreground">
                    The exception above was caused by:
                </p>
            )}
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                {type && (
                    <h3 className="min-w-0 font-mono text-[0.8125rem] font-semibold break-all text-foreground">
                        {type}
                    </h3>
                )}
                <Handled exception={exception} />
            </div>
            {value && (
                <p className="break-words whitespace-pre-wrap text-body sm:text-sm">
                    {value}
                </p>
            )}
            {exception.frames.length > 0 && (
                <ol className="flex min-w-0 flex-col divide-y divide-border overflow-hidden rounded-lg ring-1 ring-edge">
                    {frameRows(exception.frames, state.all).flatMap((row) => {
                        if (row.kind === 'frame') {
                            return [frame(row.index, row.frame)];
                        }

                        const key = `${position}:group:${row.start}`;
                        const open = isOpen(key, false);
                        const count = row.frames.length;

                        return [
                            <li key={key} className="bg-muted/40">
                                <button
                                    type="button"
                                    aria-expanded={open}
                                    onClick={() => toggle(key, !open)}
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
                            </li>,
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

const VIEWS = [
    [false, 'App frames'],
    [true, 'All frames'],
] as const;

/**
 * The exceptions of the event with their frames, the most recent call
 * first. App frames show, and each run of system frames is one button with
 * its count. "Copy the trace" copies every frame as plain text.
 */
export function StackTrace({ exceptions }: { exceptions: ExceptionValue[] }) {
    const [state, setState] = useState<TraceState>({
        all: false,
        toggled: {},
    });
    const frames = exceptions.flatMap((exception) => exception.frames);
    const mixed =
        frames.some((frame) => frame.in_app) &&
        frames.some((frame) => !frame.in_app);
    const toggle = (key: string, open: boolean) =>
        setState((current) => ({
            ...current,
            toggled: { ...current.toggled, [key]: open },
        }));

    return (
        <DeferredSection
            title={
                exceptions.length > 1
                    ? `Exception chain (${exceptions.length})`
                    : 'Stack trace'
            }
            errorTitle="The stack trace did not show."
        >
            {() =>
                exceptions.length === 0 ? (
                    <p className="text-muted-foreground sm:text-sm">
                        This event has no stack trace.
                    </p>
                ) : (
                    <>
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            {mixed && (
                                <div
                                    role="group"
                                    aria-label="Frames"
                                    className="inline-flex gap-0.5 rounded-lg bg-muted p-0.5"
                                >
                                    {VIEWS.map(([all, label]) => (
                                        <Button
                                            key={label}
                                            variant="ghost"
                                            size="sm"
                                            aria-pressed={state.all === all}
                                            onClick={() =>
                                                setState((current) => ({
                                                    ...current,
                                                    all,
                                                }))
                                            }
                                            // 44 px on a touch screen (QA-mobile-2).
                                            className="text-muted-foreground aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-xs pointer-coarse:h-11"
                                        >
                                            {label}
                                        </Button>
                                    ))}
                                </div>
                            )}
                            <div className="ml-auto">
                                <CopyButton
                                    value={traceText(exceptions)}
                                    label="Copy the trace"
                                    showLabel
                                />
                            </div>
                        </div>
                        {exceptions.map((exception, position) => (
                            <Exception
                                key={position}
                                exception={exception}
                                position={position}
                                state={state}
                                toggle={toggle}
                            />
                        ))}
                    </>
                )
            }
        </DeferredSection>
    );
}
