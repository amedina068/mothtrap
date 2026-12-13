import type { Channel } from '@/components/channels/ChannelList';
import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { useMutation } from '@/hooks/use-mutation';
import { destroy } from '@/routes/channels';

type DeleteChannelDialogProps = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    /** Stays set while the dialog closes, so the title keeps the name. */
    channel: Channel | null;
};

function result(rules: number): string {
    if (rules === 0) {
        return 'No alert rule sends here. You cannot undo the delete.';
    }

    const subject =
        rules === 1 ? '1 alert rule stops' : `${rules} alert rules stop`;

    return `${subject} sending here. The rules stay. You cannot undo the delete.`;
}

export function DeleteChannelDialog({
    open,
    onOpenChange,
    channel,
}: DeleteChannelDialogProps) {
    const { run, processing } = useMutation();

    return (
        <ConfirmDialog
            open={open}
            onOpenChange={onOpenChange}
            title={`Delete ${channel?.name ?? 'the channel'}?`}
            description={result(channel?.rules_count ?? 0)}
            confirmLabel="Delete the channel"
            processing={processing('delete')}
            onConfirm={() => {
                if (channel) {
                    run('delete', destroy(channel.id), {
                        onSuccess: () => onOpenChange(false),
                    });
                }
            }}
        />
    );
}
