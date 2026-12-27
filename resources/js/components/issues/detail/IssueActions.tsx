import { Check, ChevronDown, RotateCcw, UserRound } from 'lucide-react';
import type { ReactNode } from 'react';
import { useEffect, useRef, useState } from 'react';

import { AssigneeMenuItems } from '@/components/issues/AssigneeMenuItems';
import { DeleteIssuesMenu } from '@/components/issues/DeleteIssuesMenu';
import { MuteButton } from '@/components/issues/MuteButton';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useHotkeys } from '@/hooks/use-hotkeys';
import { useMutation, type MutationOptions } from '@/hooks/use-mutation';
import { focusAfterToast } from '@/lib/focus';
import { lastIssueList } from '@/lib/issue-history';
import { MUTE_UNTIL_WORSE, type IssueStateChange } from '@/lib/issue-state';
import { shortRelease } from '@/lib/release';
import { TOUCH } from '@/lib/touch';
import { destroy } from '@/routes/projects/issues';
import type { IssueSummary } from '@/types/issues';
import type { Member } from '@/types/members';

type IssueActionsProps = {
    issue: IssueSummary;
    members: Member[];
    /** False for a member who can only read the issue. */
    canUpdate: boolean;
    /** The "Ticket" menu. It comes after "Assign". */
    ticketMenu?: ReactNode;
    /** True for an admin and an owner. */
    canDelete: boolean;
};

/**
 * Resolve, mute, assign and delete one issue. Each change shows a toast with Undo.
 * All controls wait for the running request, because a second visit
 * cancels the first one and its Undo toast. After a status change, the
 * focus moves to the button of the new state (QA-a11y-4).
 */
export function IssueActions({
    issue,
    members,
    canUpdate,
    ticketMenu,
    canDelete,
}: IssueActionsProps) {
    const { processing, changeIssueState } = useMutation();
    const [assignOpen, setAssignOpen] = useState(false);
    const group = useRef<HTMLDivElement>(null);
    const stateButton = useRef<HTMLButtonElement>(null);
    const shownStatus = useRef(issue.status);
    // The user clicked Undo in the toast of a change of this toolbar.
    const undoClicked = useRef(false);
    // The button of the new state gets the focus when the request ends.
    const focusState = useRef(false);
    const busy = processing();
    const stateKey = issue.status === 'muted' ? 'mute' : 'status';

    useEffect(() => {
        if (shownStatus.current !== issue.status) {
            shownStatus.current = issue.status;
            const active = document.activeElement;
            // The Undo answer can come before the clicked toast unmounts, so
            // the focus can still be on Undo. The flag tells that focus apart
            // from a focus that the user moved to another part of the page,
            // which stays (B-051).
            const fromUndo = undoClicked.current;
            undoClicked.current = false;
            focusState.current =
                fromUndo ||
                active === null ||
                active === document.body ||
                group.current?.contains(active) === true;
        }

        // The new status comes before the end of its request. Until then, the
        // new button can be disabled, and a disabled button takes no focus.
        if (focusState.current && !busy) {
            focusState.current = false;
            focusAfterToast(stateButton.current);
        }
    }, [issue.status, busy]);

    const onUndo = () => {
        undoClicked.current = true;
    };

    // An unmute and an Undo also use the key of the mute, so the spinner is
    // on the button of the change. Only an Undo of an assign keeps the focus.
    const change = (
        key: string,
        next: IssueStateChange,
        options: MutationOptions = {},
    ) =>
        changeIssueState(key, issue.project_id, [issue], next, {
            ...options,
            onUndo: key === 'assign' ? undefined : onUndo,
        });

    // `IssueShortcuts` shows the same keys in its help dialog.
    useHotkeys(
        [
            ...(issue.status === 'unresolved'
                ? [
                      {
                          key: 'e',
                          label: 'Resolve the issue',
                          run: () => change('status', { status: 'resolved' }),
                      },
                      {
                          key: 'm',
                          label: 'Mute the issue until it gets worse',
                          run: () => change('mute', MUTE_UNTIL_WORSE),
                      },
                  ]
                : []),
            {
                key: 'a',
                label: 'Assign the issue',
                run: () => setAssignOpen(true),
            },
        ],
        { enabled: canUpdate && !busy },
    );

    if (!canUpdate) {
        return (
            <p className="text-sm text-muted-foreground xl:max-w-xs">
                You can view this issue. Ask an admin to change its status.
            </p>
        );
    }

    return (
        <div
            ref={group}
            role="group"
            aria-label="Issue actions"
            className="flex flex-wrap items-center gap-2"
        >
            {issue.status === 'unresolved' ? (
                <>
                    <div className="inline-flex">
                        <Button
                            ref={stateButton}
                            size="sm"
                            className={`rounded-r-none ${TOUCH}`}
                            loading={processing('status')}
                            disabled={busy}
                            onClick={() =>
                                change('status', { status: 'resolved' })
                            }
                        >
                            {!processing('status') && <Check />} Resolve
                        </Button>
                        <DropdownMenu modal={false}>
                            <DropdownMenuTrigger asChild>
                                <Button
                                    size="sm"
                                    className={`rounded-l-none border-l border-primary-foreground/20 px-2 ${TOUCH} pointer-coarse:w-11`}
                                    disabled={busy}
                                    aria-label="More resolve options"
                                >
                                    <ChevronDown />
                                </Button>
                            </DropdownMenuTrigger>
                            <DropdownMenuContent align="start" className="w-64">
                                <DropdownMenuItem
                                    onSelect={() =>
                                        change('status', { status: 'resolved' })
                                    }
                                >
                                    Resolve now
                                </DropdownMenuItem>
                                <DropdownMenuItem
                                    disabled={!issue.last_release}
                                    onSelect={() =>
                                        change('status', {
                                            status: 'resolved',
                                            in_next_release: true,
                                        })
                                    }
                                >
                                    <div className="grid">
                                        <span>Resolve in the next release</span>
                                        <span className="text-xs text-muted-foreground">
                                            {issue.last_release
                                                ? `Events of ${shortRelease(issue.last_release)} do not open it again.`
                                                : 'The issue has no release.'}
                                        </span>
                                    </div>
                                </DropdownMenuItem>
                            </DropdownMenuContent>
                        </DropdownMenu>
                    </div>

                    <MuteButton
                        label="Mute"
                        loading={processing('mute')}
                        disabled={busy}
                        onMute={(next, options) =>
                            change('mute', next, options)
                        }
                        // After a mute, Unmute replaces the button.
                        fallbackFocus={stateButton}
                    />
                </>
            ) : (
                <Button
                    ref={stateButton}
                    size="sm"
                    variant="outline"
                    className={TOUCH}
                    loading={processing(stateKey)}
                    disabled={busy}
                    onClick={() => change(stateKey, { status: 'unresolved' })}
                >
                    {!processing(stateKey) && <RotateCcw />}
                    {issue.status === 'muted' ? 'Unmute' : 'Unresolve'}
                </Button>
            )}

            <DropdownMenu
                modal={false}
                open={assignOpen}
                onOpenChange={setAssignOpen}
            >
                <DropdownMenuTrigger asChild>
                    <Button
                        size="sm"
                        variant="outline"
                        className={`max-w-full ${TOUCH}`}
                        loading={processing('assign')}
                        disabled={busy}
                    >
                        {!busy && <UserRound />}
                        {issue.assignee ? (
                            <span className="truncate">
                                Assignee: {issue.assignee.name}
                            </span>
                        ) : (
                            'Assign'
                        )}
                        <ChevronDown />
                    </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent
                    align="start"
                    className="max-h-72 w-56 overflow-y-auto"
                >
                    <AssigneeMenuItems
                        members={members}
                        current={issue.assignee?.id ?? null}
                        onAssign={(id) => change('assign', { assignee_id: id })}
                    />
                </DropdownMenuContent>
            </DropdownMenu>

            {ticketMenu}

            {canDelete && (
                <DeleteIssuesMenu
                    issues={[issue]}
                    list={() => lastIssueList(issue.project_id)}
                    route={destroy({
                        project: issue.project_id,
                        issue: issue.id,
                    })}
                    disabled={busy}
                />
            )}
        </div>
    );
}
