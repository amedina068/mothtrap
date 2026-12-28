import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import type { ConfirmRemovalDialogProps } from '@/hooks/use-confirm-removal';
import type { Channel } from '@/types/channels';

type DeleteChannelDialogProps = ConfirmRemovalDialogProps & {
    /** Stays set while the dialog closes, so the title keeps the name. */
    channel: Channel | null;
};

const PAGERDUTY =
    ' Its open incidents stay open in PagerDuty, so close them there.';

function result(rules: number): string {
    if (rules === 0) {
        return 'No alert rule sends here. You cannot undo the delete.';
    }

    const subject =
        rules === 1 ? '1 alert rule stops' : `${rules} alert rules stop`;

    return `${subject} sending here. The rules stay. You cannot undo the delete.`;
}

export function DeleteChannelDialog({
    channel,
    ...dialog
}: DeleteChannelDialogProps) {
    return (
        <ConfirmDialog
            {...dialog}
            title={`Delete ${channel?.name ?? 'the channel'}?`}
            description={
                result(channel?.rules_count ?? 0) +
                (channel?.type === 'pagerduty' ? PAGERDUTY : '')
            }
            confirmLabel="Delete the channel"
        />
    );
}
