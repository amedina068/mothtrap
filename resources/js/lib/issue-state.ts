import type { Errors, UrlMethodPair } from '@inertiajs/core';

import { assign, bulk, status } from '@/routes/projects/issues';
import type { IssueStatus } from '@/types/issues';

/**
 * The input of the server class IssueStateChange. Send only the fields that
 * change. Send `in_next_release` only as true: the server refuses it next
 * to `in_release`, also when it is false.
 */
export type IssueStateChange = {
    status?: IssueStatus;
    in_release?: string;
    in_next_release?: true;
    muted_until?: string | null;
    assignee_id?: number | null;
};

/**
 * The state of an issue in the props before the action. A field that the
 * props do not have stays undefined. Then the action gets no Undo.
 */
export type IssueStateSnapshot = {
    id: number;
    status: IssueStatus;
    resolved_in_release?: string | null;
    resolved_in_next_release?: boolean;
    muted_until?: string | null;
    assignee?: { id: number } | null;
};

export type UndoGroup = { ids: number[]; change: IssueStateChange };

/**
 * One issue goes to its status or assignee endpoint. More issues go to the
 * bulk endpoint, which takes at most 100 ids.
 */
export function issueStateRequest(
    project: number,
    ids: number[],
    change: IssueStateChange,
): { route: UrlMethodPair; data: IssueStateChange & { ids?: number[] } } {
    if (ids.length > 1) {
        return { route: bulk(project), data: { ids, ...change } };
    }

    const endpoint = change.status === undefined ? assign : status;

    return { route: endpoint({ project, issue: ids[0] }), data: change };
}

function inverse(
    snapshot: IssueStateSnapshot,
    change: IssueStateChange,
): IssueStateChange | null {
    const result: IssueStateChange = {};

    if (change.status !== undefined) {
        result.status = snapshot.status;

        if (snapshot.status === 'resolved') {
            if (snapshot.resolved_in_release === undefined) {
                return null;
            }

            if (snapshot.resolved_in_next_release === true) {
                result.in_next_release = true;
            } else if (snapshot.resolved_in_release !== null) {
                result.in_release = snapshot.resolved_in_release;
            }
        }

        if (snapshot.status === 'muted') {
            if (snapshot.muted_until === undefined) {
                return null;
            }

            result.muted_until = snapshot.muted_until;
        }
    }

    if ('assignee_id' in change) {
        if (snapshot.assignee === undefined) {
            return null;
        }

        result.assignee_id = snapshot.assignee?.id ?? null;
    }

    return Object.keys(result).length > 0 ? result : null;
}

/**
 * The Undo of an action, as one plain state change for each group of issues
 * with the same previous state. Undo sends only the fields that the action
 * changed, with the values of the snapshot. It does not compare with the
 * current state: the last change wins, also over a change by another user
 * or a regression from the ingest. The server writes an activity row for
 * each Undo. It returns null when a snapshot does not have an old value.
 */
export function undoGroups(
    snapshots: IssueStateSnapshot[],
    change: IssueStateChange,
): UndoGroup[] | null {
    const groups = new Map<string, UndoGroup>();

    for (const snapshot of snapshots) {
        const undo = inverse(snapshot, change);

        if (undo === null) {
            return null;
        }

        const key = JSON.stringify(undo);
        const group = groups.get(key);

        if (group) {
            group.ids.push(snapshot.id);
        } else {
            groups.set(key, { ids: [snapshot.id], change: undo });
        }
    }

    return groups.size > 0 ? [...groups.values()] : null;
}

/** The toast text when the server refuses an Undo with a 422. */
export function undoErrorMessage(errors: Errors): string {
    if (errors.muted_until) {
        return 'Could not undo. The old mute end time is in the past. Set a new mute.';
    }

    if (errors.assignee_id) {
        return 'Could not undo. The old assignee is not a member now. Choose an assignee.';
    }

    return 'Could not undo. Reload the page, then try again.';
}
