import type { RefObject } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';

type RemoveMemberDialogProps = {
    /**
     * The name of the last member that the user chose to remove. It stays
     * set after the dialog closes, so the title does not change during the
     * close.
     */
    memberName: string;
    /** True when the user removes their own membership. */
    self: boolean;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    onConfirm: () => void;
    processing: boolean;
    /** Gets the focus after the remove deletes the row of the member. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/**
 * Asks before the page removes a member. The dialog stays open after a
 * failed request, so the user can try again.
 */
export function RemoveMemberDialog({
    memberName,
    self,
    open,
    onOpenChange,
    onConfirm,
    processing,
    fallbackFocus,
}: RemoveMemberDialogProps) {
    return (
        <ConfirmDialog
            open={open}
            onOpenChange={onOpenChange}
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
            processing={processing}
            onConfirm={onConfirm}
            fallbackFocus={fallbackFocus}
        />
    );
}
