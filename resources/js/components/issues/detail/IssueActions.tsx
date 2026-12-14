import type { Errors } from '@inertiajs/core';
import {
    BellOff,
    Check,
    ChevronDown,
    RotateCcw,
    UserRound,
} from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent } from 'react';

import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useMutation } from '@/hooks/use-mutation';
import { validationErrorMessage } from '@/lib/http-errors';
import type { IssueStateChange } from '@/lib/issue-state';
import type { IssueSummary } from '@/types/issues';
import type { Member } from '@/types/members';

type IssueActionsProps = {
    issue: IssueSummary;
    members: Member[];
    /** False for a member who can only read the issue. */
    canUpdate: boolean;
};

const MUTE_HOURS = [
    { label: 'For 1 hour', hours: 1 },
    { label: 'For 24 hours', hours: 24 },
    { label: 'For 7 days', hours: 24 * 7 },
];

// QA-mobile-2: each control is 44 px high on a touch screen.
const TOUCH = 'pointer-coarse:h-11';

function hoursFromNow(hours: number): string {
    return new Date(Date.now() + hours * 3_600_000).toISOString();
}

function muteError(errors: Errors): string {
    return errors.muted_until
        ? 'Choose a time in the future.'
        : validationErrorMessage(errors);
}

/**
 * Resolve, mute and assign one issue. Each change shows a toast with Undo.
 * After a status change, the focus moves to the button of the new state,
 * because the old button is gone (QA-a11y-4).
 */
export function IssueActions({ issue, members, canUpdate }: IssueActionsProps) {
    const { processing, changeIssueState } = useMutation();
    const group = useRef<HTMLDivElement>(null);
    const stateButton = useRef<HTMLButtonElement>(null);
    const muteButton = useRef<HTMLButtonElement>(null);
    const shownStatus = useRef(issue.status);
    const focusPending = useRef(false);
    const [dateOpen, setDateOpen] = useState(false);
    const [muteUntil, setMuteUntil] = useState('');
    const [dateError, setDateError] = useState<string>();
    const busy = processing('status');
    const assigning = processing('assign');

    useEffect(() => {
        if (shownStatus.current !== issue.status) {
            shownStatus.current = issue.status;
            const active = document.activeElement;
            // Keep a focus that the user moved to another part of the page.
            focusPending.current =
                active === null ||
                active === document.body ||
                group.current?.contains(active) === true;
        }

        // A loading button is disabled and cannot take the focus (B-039).
        if (focusPending.current && !busy) {
            focusPending.current = false;
            stateButton.current?.focus();
        }
    }, [issue.status, busy]);

    if (!canUpdate) {
        return (
            <p className="text-sm text-muted-foreground xl:max-w-xs">
                You can view this issue. Ask an admin to change its status.
            </p>
        );
    }

    const change = (key: string, next: IssueStateChange) =>
        changeIssueState(key, issue.project_id, [issue], next);

    const submitDate = (event: FormEvent) => {
        event.preventDefault();
        changeIssueState(
            'status',
            issue.project_id,
            [issue],
            { status: 'muted', muted_until: new Date(muteUntil).toISOString() },
            {
                onSuccess: () => setDateOpen(false),
                onError: (errors) => setDateError(muteError(errors)),
            },
        );
    };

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
                            loading={busy}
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
                                                ? `Events of ${issue.last_release} do not open it again.`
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
                            <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">
                                A muted issue sends no alert.
                            </DropdownMenuLabel>
                            {MUTE_HOURS.map(({ label, hours }) => (
                                <DropdownMenuItem
                                    key={hours}
                                    onSelect={() =>
                                        change('status', {
                                            status: 'muted',
                                            muted_until: hoursFromNow(hours),
                                        })
                                    }
                                >
                                    {label}
                                </DropdownMenuItem>
                            ))}
                            <DropdownMenuItem
                                onSelect={() => {
                                    setDateError(undefined);
                                    setDateOpen(true);
                                }}
                            >
                                Until a date…
                            </DropdownMenuItem>
                            <DropdownMenuSeparator />
                            <DropdownMenuItem
                                onSelect={() =>
                                    change('status', {
                                        status: 'muted',
                                        muted_until: null,
                                    })
                                }
                            >
                                Until I unmute it
                            </DropdownMenuItem>
                        </DropdownMenuContent>
                    </DropdownMenu>
                </>
            ) : (
                <Button
                    ref={stateButton}
                    size="sm"
                    variant="outline"
                    className={TOUCH}
                    loading={busy}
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
                        loading={assigning}
                    >
                        {!assigning && <UserRound />}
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
                    <DropdownMenuRadioGroup
                        value={String(issue.assignee?.id ?? '')}
                        onValueChange={(id) =>
                            change('assign', { assignee_id: Number(id) })
                        }
                    >
                        {members.map((member) => (
                            <DropdownMenuRadioItem
                                key={member.id}
                                value={String(member.id)}
                            >
                                <span className="truncate">{member.name}</span>
                            </DropdownMenuRadioItem>
                        ))}
                    </DropdownMenuRadioGroup>
                    {issue.assignee && (
                        <>
                            <DropdownMenuSeparator />
                            <DropdownMenuItem
                                onSelect={() =>
                                    change('assign', { assignee_id: null })
                                }
                            >
                                Remove the assignee
                            </DropdownMenuItem>
                        </>
                    )}
                </DropdownMenuContent>
            </DropdownMenu>

            <Dialog
                open={dateOpen}
                onOpenChange={(open) => !busy && setDateOpen(open)}
            >
                <DialogContent
                    className="sm:max-w-sm"
                    onCloseAutoFocus={(event) => {
                        // The dialog has no trigger. After a cancel, focus
                        // Mute. After a mute, Mute is gone, so focus Unmute.
                        event.preventDefault();
                        const target =
                            muteButton.current ?? stateButton.current;
                        target?.focus();
                        // A loading Unmute takes the focus when it ends.
                        focusPending.current =
                            document.activeElement !== target;
                    }}
                >
                    <DialogHeader>
                        <DialogTitle>Mute until a date</DialogTitle>
                        <DialogDescription>
                            The issue opens again at this time. The time is in
                            your time zone.
                        </DialogDescription>
                    </DialogHeader>
                    <form className="grid gap-4" onSubmit={submitDate}>
                        <Field
                            name="muted_until"
                            label="End of the mute"
                            type="datetime-local"
                            value={muteUntil}
                            onChange={(event) =>
                                setMuteUntil(event.target.value)
                            }
                            error={dateError}
                            required
                        />
                        <DialogFooter>
                            <Button
                                type="button"
                                variant="outline"
                                disabled={busy}
                                onClick={() => setDateOpen(false)}
                            >
                                Cancel
                            </Button>
                            <Button
                                type="submit"
                                loading={busy}
                                disabled={!muteUntil}
                            >
                                Mute
                            </Button>
                        </DialogFooter>
                    </form>
                </DialogContent>
            </Dialog>
        </div>
    );
}
