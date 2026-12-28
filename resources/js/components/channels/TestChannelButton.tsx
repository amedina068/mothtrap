import { Send } from 'lucide-react';
import { useState } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import { CHANNEL_BUTTON_CLASS } from '@/lib/channels';
import { test } from '@/routes/channels';
import { test as testInProject } from '@/routes/projects/channels';
import type { Channel } from '@/types/channels';

/**
 * Sends a test notification now. The server toast says what happened:
 * delivered, queued, logged or the failure with its HTTP status. On a page of
 * a project, give the project: its organization can be another one than the
 * current organization of the user.
 *
 * The test of a PagerDuty channel can wake the person on call, so the button
 * asks first.
 */
export function TestChannelButton({
    channel,
    projectId,
}: {
    channel: Pick<Channel, 'id' | 'name' | 'type'>;
    projectId?: number;
}) {
    const { run, processing } = useMutation();
    const [asks, setAsks] = useState(false);
    const send = () =>
        run(
            'test',
            projectId === undefined
                ? test(channel.id)
                : testInProject({ project: projectId, channel: channel.id }),
            { preserveState: true, onFinish: () => setAsks(false) },
        );

    const button = (
        <Button
            size="sm"
            variant="outline"
            className={CHANNEL_BUTTON_CLASS}
            loading={processing('test')}
            onClick={() =>
                channel.type === 'pagerduty' ? setAsks(true) : send()
            }
        >
            {!processing('test') && <Send aria-hidden />}
            Send a test <span className="sr-only">to {channel.name}</span>
        </Button>
    );

    return (
        <>
            {button}
            <ConfirmDialog
                open={asks}
                onOpenChange={setAsks}
                title={`Send a test to ${channel.name}?`}
                description="Mothtrap opens a test incident in PagerDuty with the severity info and closes it at once. PagerDuty can notify the person on call."
                confirmLabel="Send the test"
                destructive={false}
                processing={processing('test')}
                onConfirm={send}
            />
        </>
    );
}
