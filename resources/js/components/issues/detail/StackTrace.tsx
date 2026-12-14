import { useState } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { ExceptionBlock } from '@/components/issues/detail/ExceptionBlock';
import { Button } from '@/components/ui/button';
import { traceText } from '@/lib/stack-trace';
import type { ExceptionValue } from '@/types/issues';

type TraceState = {
    all: boolean;
    /** The frames and groups that the user opened or closed. */
    toggled: Record<string, boolean>;
};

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
                            <ExceptionBlock
                                key={position}
                                exception={exception}
                                position={position}
                                all={state.all}
                                toggled={state.toggled}
                                toggle={toggle}
                            />
                        ))}
                    </>
                )
            }
        </DeferredSection>
    );
}
