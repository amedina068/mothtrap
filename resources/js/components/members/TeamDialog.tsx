import { useForm } from '@inertiajs/react';

import { CheckboxList } from '@/components/common/CheckboxList';
import { Field } from '@/components/common/Field';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { roleLabel } from '@/lib/members';
import { store, update } from '@/routes/teams';
import type { MemberRow } from '@/types/members';
import type { TeamRow } from '@/types/teams';

type TeamDialogProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    /** Null makes a new team. */
    team: TeamRow | null;
    members: MemberRow[];
    /** The button that opened the dialog. It gets the focus after the close. */
    returnFocus: () => void;
};

/**
 * The form of a new or a changed team. Give it a new `key` each time that it
 * opens, so it starts with the saved values.
 */
export function TeamDialog({
    open,
    onOpenChange,
    team,
    members,
    returnFocus,
}: TeamDialogProps) {
    const form = useForm({
        name: team?.name ?? '',
        member_ids: team?.member_ids ?? [],
    });
    const { failure, clear, handlers } = useSaveFailure();

    function save(): void {
        clear();
        form.submit(team ? update(team.id) : store(), {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => onOpenChange(false),
            ...handlers,
        });
    }

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent
                className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-md"
                onCloseAutoFocus={(event) => {
                    event.preventDefault();
                    returnFocus();
                }}
            >
                <DialogHeader>
                    <DialogTitle className="wrap-anywhere">
                        {team ? `Edit the team ${team.name}` : 'Make a team'}
                    </DialogTitle>
                    <DialogDescription>
                        To give the team a project, open the settings of the
                        project.
                    </DialogDescription>
                </DialogHeader>
                <form
                    noValidate
                    className="flex flex-col gap-6"
                    onSubmit={(event) => {
                        event.preventDefault();
                        save();
                    }}
                >
                    <SaveFailureBanner
                        title="The team was not saved."
                        failure={failure}
                        processing={form.processing}
                    />
                    <Field
                        name="name"
                        id="team-name"
                        label="Name"
                        required
                        maxLength={100}
                        autoComplete="off"
                        placeholder="Mobile"
                        value={form.data.name}
                        error={form.errors.name}
                        onChange={(event) =>
                            form.setData('name', event.target.value)
                        }
                    />
                    <CheckboxList
                        id="team-member"
                        legend="People"
                        items={members.map((member) => ({
                            id: member.id,
                            label: (
                                <>
                                    {member.name}{' '}
                                    {member.role !== 'member' && (
                                        <span className="text-muted-foreground">
                                            {roleLabel(member.role)}, sees each
                                            project
                                        </span>
                                    )}
                                </>
                            ),
                        }))}
                        selected={form.data.member_ids}
                        onChange={(ids) => form.setData('member_ids', ids)}
                        empty="The organization has no members."
                        error={form.errors.member_ids}
                    />
                    <DialogFooter>
                        <Button
                            type="button"
                            variant="outline"
                            onClick={() => onOpenChange(false)}
                        >
                            Cancel
                        </Button>
                        <Button type="submit" loading={form.processing}>
                            {team ? 'Save the team' : 'Make the team'}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
