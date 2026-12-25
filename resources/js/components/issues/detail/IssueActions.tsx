import {
    BellOff,
    Check,
    ChevronDown,
    RotateCcw,
    UserRound,
} from 'lucide-react';
import type { ReactNode } from 'react';
import { useEffect, useRef, useState } from 'react';

import { AssigneeMenuItems } from '@/components/issues/AssigneeMenuItems';
import { MuteMenuItems } from '@/components/issues/MuteMenuItems';
import {
    MuteUntilDialog,
    muteUntilError,
} from '@/components/issues/MuteUntilDialog';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useMutation } from '@/hooks/use-mutation';
import { focusAfterToast } from '@/lib/focus';
import type { IssueStateChange } from '@/lib/issue-state';
import { shortRelease } from '@/lib/release';
import { TOUCH } from '@/lib/touch';
import type { IssueSummary } from '@/types/issues';
import type { Member } from '@/types/members';

type IssueActionsProps = {
    issue: IssueSummary;
    members: Member[];
    /** False for a member who can only read the issue. */
    canUpdate: boolean;
    /** The "Ticket" menu. It comes after "Assign". */
    ticketMenu?: ReactNode;
};

/**
 * Resolve, mute and assign one issue. Each change shows a toast with Undo.
 * All controls wait for the running request, because a second visit
 * cancels the first one and its Undo toast. After a status change, the
 * focus moves to the button of the new state (QA-a11y-4).
 */
export function IssueActions({
    issue,
    members,
    canUpdate,
    ticketMenu,
}: IssueActionsProps) {
    const { processing, changeIssueState } = useMutation();
    const group = useRef<HTMLDivElement>(null);
    const stateButton = useRef<HTMLButtonElement>(null);
    const muteButton = useRef<HTMLButtonElement>(null);
    const shownStatus = useRef(issue.status);
    // The user clicked Undo in the toast of a change of this toolbar.
    const undoClicked = useRef(false);
    const [dateOpen, setDateOpen] = useState(false);
    const [dateError, setDateError] = useState<string>();
    const busy = processing();

    useEffect(() => {
        if (shownStatus.current === issue.status) {
            return;
        }

        shownStatus.current = issue.status;
        const active = document.activeElement;
        // The Undo answer can come before the clicked toast unmounts, so
        // the focus can still be on Undo. The flag tells that focus apart
        // from a focus that the user moved to another part of the page,
        // which stays (B-051).
        const fromUndo = undoClicked.current;
        undoClicked.current = false;

        if (
            fromUndo ||
            active === null ||
            active === document.body ||
            group.current?.contains(active)
        ) {
            focusAfterToast(stateButton.current);
        }
    }, [issue.status]);

    if (!canUpdate) {
        return (
            <p className="text-sm text-muted-foreground xl:max-w-xs">
                You can view this issue. Ask an admin to change its status.
            </p>
        );
    }

    const onUndo = () => {
        undoClicked.current = true;
    };

    // Only an Undo of a status change moves the focus.
    const change = (key: string, next: IssueStateChange) =>
        changeIssueState(key, issue.project_id, [issue], next, {
            onUndo: key === 'status' ? onUndo : undefined,
        });

    const mute = (mutedUntil: string | null) =>
        change('status', { status: 'muted', muted_until: mutedUntil });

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
                            {!busy && <Check />} Resolve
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

                    <DropdownMenu modal={false}>
                        <DropdownMenuTrigger asChild>
                            <Button
                                ref={muteButton}
                                size="sm"
                                variant="outline"
                                className={TOUCH}
                                disabled={busy}
                            >
                                <BellOff /> Mute <ChevronDown />
                            </Button>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="start">
                            <MuteMenuItems
                                onMute={mute}
                                onPickDate={() => {
                                    setDateError(undefined);
                                    setDateOpen(true);
                                }}
                            />
                        </DropdownMenuContent>
                    </DropdownMenu>
                </>
            ) : (
                <Button
                    ref={stateButton}
                    size="sm"
                    variant="outline"
                    className={TOUCH}
                    loading={processing('status')}
                    disabled={busy}
                    onClick={() => change('status', { status: 'unresolved' })}
                >
                    {!busy && <RotateCcw />}
                    {issue.status === 'muted' ? 'Unmute' : 'Unresolve'}
                </Button>
            )}

            <DropdownMenu modal={false}>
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

            <MuteUntilDialog
                open={dateOpen}
                onOpenChange={setDateOpen}
                processing={busy}
                error={dateError}
                onSubmit={(mutedUntil) =>
                    changeIssueState(
                        'status',
                        issue.project_id,
                        [issue],
                        { status: 'muted', muted_until: mutedUntil },
                        {
                            onUndo,
                            onSuccess: () => setDateOpen(false),
                            onError: (errors) =>
                                setDateError(muteUntilError(errors)),
                        },
                    )
                }
                onCloseAutoFocus={(event) => {
                    // After a cancel, focus Mute. After a mute, Mute is
                    // gone, so focus Unmute.
                    event.preventDefault();
                    (muteButton.current ?? stateButton.current)?.focus();
                }}
            />
        </div>
    );
}
