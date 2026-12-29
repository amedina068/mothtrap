import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import type { ConfirmRemovalDialogProps } from '@/hooks/use-confirm-removal';
import type { TeamRow } from '@/types/teams';

type DeleteTeamDialogProps = ConfirmRemovalDialogProps & {
    /** The last team that the user chose to delete. */
    team: TeamRow | null;
};

/**
 * Asks before the page deletes a team. It names the projects of the team,
 * because its members lose them.
 */
export function DeleteTeamDialog({ team, ...dialog }: DeleteTeamDialogProps) {
    const projects = team?.projects ?? [];

    return (
        <ConfirmDialog
            {...dialog}
            title={`Delete the team ${team?.name ?? ''}?`}
            description={
                projects.length === 0
                    ? 'The people stay in the organization. The team has no restricted project.'
                    : `The people stay in the organization. They can no longer see ${projects.join(', ')}, unless another of their teams can. Their assigned issues there get no assignee.`
            }
            confirmLabel="Delete the team"
        />
    );
}
