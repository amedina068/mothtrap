import { Head } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { useRef, useState } from 'react';

import { ChannelForm } from '@/components/channels/ChannelForm';
import { ChannelList } from '@/components/channels/ChannelList';
import { DeleteChannelDialog } from '@/components/channels/DeleteChannelDialog';
import { MailLoggingBanner } from '@/components/channels/MailLoggingBanner';
import { TestChannelButton } from '@/components/channels/TestChannelButton';
import { EmptyState } from '@/components/common/EmptyState';
import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import { Button } from '@/components/ui/button';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { CHANNEL_BUTTON_CLASS } from '@/lib/channels';
import {
    addToRules,
    index as channelsIndex,
    destroy as destroyChannel,
} from '@/routes/channels';
import type { Channel, ChannelField } from '@/types/channels';

type IndexProps = {
    channels: Channel[];
    types: string[];
    fields: Record<string, ChannelField[]>;
    can: { manage: boolean };
};

export default function Index({ channels, types, fields, can }: IndexProps) {
    const heading = useRef<HTMLHeadingElement>(null);
    // A new key for each open gives the form fresh values.
    const [form, setForm] = useState({
        open: false,
        key: 0,
        channel: null as Channel | null,
    });
    const removal = useConfirmRemoval((channel: Channel) =>
        destroyChannel(channel.id),
    );
    // A new signing secret from the flash. It is not in the props.
    const [newSecret, setNewSecret] = useState<string | null>(null);

    // The channel that this visit of the page added.
    const [newChannel, setNewChannel] = useState<number | null>(null);
    const { run, processing } = useMutation();

    const openForm = (channel: Channel | null) =>
        setForm((current) => ({ open: true, key: current.key + 1, channel }));

    const addButton = (
        <Button className={CHANNEL_BUTTON_CLASS} onClick={() => openForm(null)}>
            <Plus aria-hidden />
            Add a channel
        </Button>
    );

    // A channel with some rules is a choice of the team, so only a new channel
    // and a channel with no rule get the action.
    const canJoinRules = (channel: Channel) =>
        channel.other_rules_count > 0 &&
        (channel.rules_count === 0 || channel.id === newChannel);

    return (
        <AppLayout breadcrumbs={[{ title: 'Channels', href: channelsIndex() }]}>
            <Head title="Channels" />

            <div className="flex flex-col gap-8">
                <div className="flex flex-wrap items-start justify-between gap-4">
                    <div className="flex flex-col gap-1">
                        <h1
                            ref={heading}
                            tabIndex={-1}
                            className="text-xl font-semibold outline-none"
                        >
                            Channels
                        </h1>
                        <p className="text-muted-foreground sm:text-sm">
                            Alerts go to these places. The rules of each project
                            choose their channels.
                        </p>
                    </div>
                    {/* With no channel, the empty state has the one primary action. */}
                    {can.manage && channels.length > 0 && addButton}
                </div>

                {channels.some((channel) => channel.type === 'email') && (
                    <MailLoggingBanner />
                )}

                {newSecret && (
                    <OneTimeSecretBanner
                        title="Copy the signing secret now."
                        hint="To get a new secret, edit the channel and make a new signing secret."
                        copyLabel="Copy the signing secret"
                        value={newSecret}
                        onDone={() => setNewSecret(null)}
                        focusAfterDone={heading}
                    />
                )}

                {channels.length > 0 ? (
                    <ChannelList
                        channels={channels}
                        canManage={can.manage}
                        actions={(channel) => (
                            <>
                                {canJoinRules(channel) && (
                                    <Button
                                        size="sm"
                                        variant="outline"
                                        className={CHANNEL_BUTTON_CLASS}
                                        loading={processing(
                                            `rules-${channel.id}`,
                                        )}
                                        onClick={() =>
                                            run(
                                                `rules-${channel.id}`,
                                                addToRules(channel.id),
                                                {
                                                    preserveState: true,
                                                    // The button goes away.
                                                    onSuccess: () =>
                                                        heading.current?.focus(),
                                                },
                                            )
                                        }
                                    >
                                        Add to all alert rules{' '}
                                        <span className="sr-only">
                                            for {channel.name}
                                        </span>
                                    </Button>
                                )}
                                <TestChannelButton channel={channel} />
                            </>
                        )}
                        onEdit={openForm}
                        onDelete={removal.ask}
                    />
                ) : can.manage ? (
                    <EmptyState
                        title="No channels."
                        description="Add an email address, a Slack, Teams, Google Chat or Discord webhook, a Telegram bot, a PagerDuty service, or your own webhook."
                        action={addButton}
                    />
                ) : (
                    <EmptyState
                        variant="permission"
                        title="No channels."
                        description="Ask an admin of the organization to add a channel."
                    />
                )}
            </div>

            {can.manage && (
                <>
                    <ChannelForm
                        key={form.key}
                        open={form.open}
                        onOpenChange={(open) =>
                            setForm((current) => ({ ...current, open }))
                        }
                        channel={form.channel}
                        types={types}
                        fields={fields}
                        onNewSecret={setNewSecret}
                        onCreated={setNewChannel}
                        fallbackFocus={heading}
                    />
                    <DeleteChannelDialog
                        channel={removal.target}
                        {...removal.dialog}
                        fallbackFocus={heading}
                    />
                </>
            )}
        </AppLayout>
    );
}
