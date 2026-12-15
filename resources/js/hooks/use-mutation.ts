import type {
    RequestPayload,
    UrlMethodPair,
    VisitOptions,
} from '@inertiajs/core';
import { router } from '@inertiajs/react';
import { useCallback, useRef, useState } from 'react';
import { toast } from 'sonner';

import { flashToastId } from '@/lib/flashToast';
import { validationErrorMessage } from '@/lib/http-errors';
import type {
    IssueStateChange,
    IssueStateSnapshot,
    UndoGroup,
} from '@/lib/issue-state';
import {
    issueStateRequest,
    undoErrorMessage,
    undoGroups,
} from '@/lib/issue-state';

export type MutationOptions = Omit<VisitOptions, 'method' | 'data'> & {
    data?: RequestPayload;
};

/** The options of changeIssueState. */
export type IssueStateOptions = MutationOptions & {
    /** Runs when the user clicks Undo, before the Undo request starts. */
    onUndo?: () => void;
};

const UNDO_DURATION = 10_000;

/**
 * Sends the mutations of one component through the Inertia router. A key
 * names one control, for example "rotate" or "bulk". While a request of a
 * key runs, `run` with the same key sends nothing and returns false. Give
 * `processing(key)` to the `loading` prop of the Button. Without a key,
 * `processing()` is true while any request runs.
 *
 * If the caller gives no `onError`, a 422 shows the first server message
 * as a toast. lib/http-errors.ts shows the other errors.
 */
export function useMutation() {
    const inFlight = useRef(new Set<string>());
    const [pending, setPending] = useState<ReadonlySet<string>>(new Set());

    const run = useCallback(
        (key: string, route: UrlMethodPair, options: MutationOptions = {}) => {
            if (inFlight.current.has(key)) {
                return false;
            }

            inFlight.current.add(key);
            setPending(new Set(inFlight.current));

            router.visit(route, {
                preserveScroll: true,
                ...options,
                onError:
                    options.onError ??
                    ((errors) => toast.error(validationErrorMessage(errors))),
                onFinish: (visit) => {
                    inFlight.current.delete(key);
                    setPending(new Set(inFlight.current));
                    options.onFinish?.(visit);
                },
            });

            return true;
        },
        [],
    );

    const processing = useCallback(
        (key?: string) =>
            key === undefined ? pending.size > 0 : pending.has(key),
        [pending],
    );

    /**
     * Sends the groups of an Undo one after the other, because Inertia
     * cancels a running visit when a new one starts. A 422 on one group
     * shows a toast, and the next groups still run. Thus a bulk Undo can
     * be partial.
     */
    const sendUndo = useCallback(
        (key: string, project: number, groups: UndoGroup[]) => {
            const send = ([group, ...rest]: UndoGroup[]) => {
                if (group === undefined) {
                    return;
                }

                const { route, data } = issueStateRequest(
                    project,
                    group.ids,
                    group.change,
                );
                run(key, route, {
                    preserveState: true,
                    data,
                    onError: (errors) => toast.error(undoErrorMessage(errors)),
                    onFinish: () => send(rest),
                });
            };

            send(groups);
        },
        [run],
    );

    /**
     * Changes the state of one or more issues of a project. Give the issues
     * from the props before the change. The success toast of the server
     * then gets an Undo action that restores these values. The change and
     * its Undo keep the page state, so the page keeps its focus (B-040).
     * `options` can add callbacks, for example `onSuccess` and `onUndo`.
     */
    const changeIssueState = useCallback(
        (
            key: string,
            project: number,
            issues: IssueStateSnapshot[],
            change: IssueStateChange,
            { onUndo, ...options }: IssueStateOptions = {},
        ) => {
            const undo = undoGroups(issues, change);
            const { route, data } = issueStateRequest(
                project,
                issues.map((issue) => issue.id),
                change,
            );

            return run(key, route, {
                preserveState: true,
                ...options,
                data,
                onFlash: (flash) => {
                    if (undo === null || flash.toast?.type !== 'success') {
                        return;
                    }

                    toast.success(flash.toast.message, {
                        id: flashToastId(),
                        duration: UNDO_DURATION,
                        action: {
                            label: 'Undo',
                            onClick: () => {
                                onUndo?.();
                                sendUndo(key, project, undo);
                            },
                        },
                    });
                },
            });
        },
        [run, sendUndo],
    );

    return { run, processing, changeIssueState };
}
