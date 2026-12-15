import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import type { ConfirmRemovalDialogProps } from '@/hooks/use-confirm-removal';

type RemoveMemberDialogProps = ConfirmRemovalDialogProps & {
    /**
     * The name of the last member that the user chose to remove. It stays
     * set after the dialog closes, so the title does not change during the
     * close.
     */
    memberName: string;
    /** True when the user removes their own membership. */
    self: boolean;
};

/**
 * Asks before the page removes a member. The dialog stays open after a
 * failed request, so the user can try again.
 */
export function RemoveMemberDialog({
    memberName,
    self,
    ...dialog
}: RemoveMemberDialogProps) {
    return (
        <ConfirmDialog
            {...dialog}
            title={
                self
                    ? 'Leave the organization?'
                    : `Remove ${memberName} from the organization?`
            }
            description={
                self
                    ? 'You lose access to the projects of the organization. Your assigned issues get no assignee. To come back, you need a new invitation.'
                    : `${memberName} loses access to the projects of the organization. Their assigned issues get no assignee.`
            }
            confirmLabel={self ? 'Leave the organization' : 'Remove the member'}
        />
    );
}
