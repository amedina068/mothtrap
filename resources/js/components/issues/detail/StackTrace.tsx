import { useState } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { ExceptionBlock } from '@/components/issues/detail/ExceptionBlock';
import {
    MinifiedHint,
    SkippedMapsHint,
} from '@/components/issues/detail/MinifiedHint';
import { Button } from '@/components/ui/button';
import { isMinified } from '@/lib/minified';
import { exceptionLink, firstFrame, traceText } from '@/lib/stack-trace';
import type { ExceptionValue } from '@/types/issues';

type TraceState = {
    all: boolean;
    /** True when the minified frames of a source-mapped event show. */
    minified: boolean;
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
 * its count. "Copy the trace" copies every frame as plain text. When the
 * server applied a source map, the original frames show first, and a button
 * shows the minified frames.
 */
export function StackTrace({
    exceptions: original,
    heading,
    release = null,
    projectId,
}: {
    exceptions: ExceptionValue[];
    /** The title of the page. The trace does not repeat it. */
    heading?: string;
    /** The release of the event, for the command that uploads source maps. */
    release?: string | null;
    projectId?: number;
}) {
    const [state, setState] = useState<TraceState>({
        all: false,
        minified: false,
        toggled: {},
    });
    const mapped = original.some((exception) => exception.raw_frames);
    const exceptions =
        mapped && state.minified
            ? original.map((exception) => ({
                  ...exception,
                  frames: exception.raw_frames ?? exception.frames,
              }))
            : original;
    const frames = exceptions.flatMap((exception) => exception.frames);
    const mixed =
        frames.some((frame) => frame.in_app) &&
        frames.some((frame) => !frame.in_app);
    const toggle = (key: string, open: boolean) =>
        setState((current) => ({
            ...current,
            toggled: { ...current.toggled, [key]: open },
        }));

    // One hint for the whole trace: the first exception that opens in a
    // minified file of the app. The code of a bundler has no source to upload.
    // With a source map, the button shows the minified frames.
    const skipped = exceptions.findIndex(({ frames }) =>
        frames.some((frame) => frame.source_map_skipped),
    );
    const minified =
        mapped || skipped !== -1
            ? -1
            : exceptions.findIndex(({ frames }) => {
                  const frame = frames[firstFrame(frames)];

                  return frame?.in_app && isMinified(frame);
              });

    return (
        <DeferredSection
            title={
                exceptions.length > 1
                    ? `Exception chain (${exceptions.length})`
                    : 'Stack trace'
            }
            errorTitle="The stack trace did not show."
            actions={
                exceptions.length > 0 && (
                    <div className="flex flex-wrap items-center gap-2">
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

                        {mapped && (
                            <Button
                                variant="outline"
                                size="sm"
                                onClick={() =>
                                    setState((current) => ({
                                        ...current,
                                        minified: !current.minified,
                                        toggled: {},
                                    }))
                                }
                                className="pointer-coarse:h-11"
                            >
                                {state.minified
                                    ? 'Show original frames'
                                    : 'Show minified frames'}
                            </Button>
                        )}
                        <CopyButton
                            value={traceText(exceptions)}
                            label="Copy the trace"
                            showLabel
                        />
                    </div>
                )
            }
        >
            {() =>
                exceptions.length === 0 ? (
                    <p className="text-muted-foreground sm:text-sm">
                        This event has no stack trace.
                    </p>
                ) : (
                    <>
                        {exceptions.map((exception, position) => (
                            <ExceptionBlock
                                key={position}
                                exception={exception}
                                position={position}
                                link={exceptionLink(exceptions, position)}
                                all={state.all}
                                toggled={state.toggled}
                                toggle={toggle}
                                heading={position === 0 ? heading : undefined}
                                hint={
                                    position === skipped ? (
                                        <SkippedMapsHint />
                                    ) : (
                                        position === minified &&
                                        projectId !== undefined && (
                                            <MinifiedHint
                                                frame={
                                                    exception.frames[
                                                        firstFrame(
                                                            exception.frames,
                                                        )
                                                    ]
                                                }
                                                release={release}
                                                projectId={projectId}
                                            />
                                        )
                                    )
                                }
                            />
                        ))}
                    </>
                )
            }
        </DeferredSection>
    );
}
