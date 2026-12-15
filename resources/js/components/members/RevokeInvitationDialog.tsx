import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import type { ConfirmRemovalDialogProps } from '@/hooks/use-confirm-removal';

type RevokeInvitationDialogProps = ConfirmRemovalDialogProps & {
    /** Stays set while the dialog closes, so the title keeps the email. */
    email: string;
};

/**
 * Asks before the page revokes an invitation. The dialog stays open after
 * a failed request, so the user can try again.
 */
export function RevokeInvitationDialog({
    email,
    ...dialog
}: RevokeInvitationDialogProps) {
    return (
        <ConfirmDialog
            {...dialog}
            title={`Revoke the invitation for ${email}?`}
            description="The link stops working. To invite this person again, make a new link."
            confirmLabel="Revoke the invitation"
        />
    );
}
