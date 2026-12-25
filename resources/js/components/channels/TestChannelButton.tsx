import { Send } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import { CHANNEL_BUTTON_CLASS } from '@/lib/channels';
import { test } from '@/routes/channels';
import type { Channel } from '@/types/channels';

/**
 * Sends a test notification now. The server toast says what happened:
 * delivered, queued, logged or the failure with its HTTP status.
 */
export function TestChannelButton({
    channel,
}: {
    channel: Pick<Channel, 'id' | 'name'>;
}) {
    const { run, processing } = useMutation();

    return (
        <Button
            size="sm"
            variant="outline"
            className={CHANNEL_BUTTON_CLASS}
            loading={processing('test')}
            onClick={() =>
                run('test', test(channel.id), { preserveState: true })
            }
        >
            {!processing('test') && <Send aria-hidden />}
            Send a test <span className="sr-only">to {channel.name}</span>
        </Button>
    );
}
