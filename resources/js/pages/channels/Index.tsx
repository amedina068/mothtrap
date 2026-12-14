import { Head } from '@inertiajs/react';
import { Plus } from 'lucide-react';
import { useRef, useState } from 'react';

import { ChannelForm } from '@/components/channels/ChannelForm';
import { ChannelList } from '@/components/channels/ChannelList';
import { DeleteChannelDialog } from '@/components/channels/DeleteChannelDialog';
import { MailLoggingBanner } from '@/components/channels/MailLoggingBanner';
import { TestChannelButton } from '@/components/channels/TestChannelButton';
import { Banner } from '@/components/common/Banner';
import { CopyField } from '@/components/common/CopyButton';
import { EmptyState } from '@/components/common/EmptyState';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import { CHANNEL_BUTTON_CLASS } from '@/lib/channels';
import type { Channel, ChannelField } from '@/types/channels';

type IndexProps = {
    channels: Channel[];
    types: string[];
    fields: Record<string, ChannelField[]>;
    can: { manage: boolean };
};

export default function Index({ channels, types, fields, can }: IndexProps) {
    // A new key for each open gives the form fresh values.
    const [form, setForm] = useState({
        open: false,
        key: 0,
        channel: null as Channel | null,
    });
    const [deleting, setDeleting] = useState({
        open: false,
        channel: null as Channel | null,
    });
    // A new signing secret from the flash. It is not in the props.
    const [newSecret, setNewSecret] = useState<string | null>(null);
    const heading = useRef<HTMLHeadingElement>(null);

    const openForm = (channel: Channel | null) =>
        setForm((current) => ({ open: true, key: current.key + 1, channel }));

    const addButton = (
        <Button className={CHANNEL_BUTTON_CLASS} onClick={() => openForm(null)}>
            <Plus aria-hidden />
            Add a channel
        </Button>
    );

    return (
        <AppLayout>
            <Head title="Notification channels" />

            <div className="flex flex-col gap-8">
                <div className="flex flex-wrap items-start justify-between gap-4">
                    <div className="flex flex-col gap-1">
                        <h1
                            ref={heading}
                            tabIndex={-1}
                            className="text-xl font-semibold"
                        >
                            Notification channels
                        </h1>
                        <p className="text-muted-foreground sm:text-sm">
                            The places where alerts go. The alert rules of each
                            project choose their channels.
                        </p>
                    </div>
                    {/* With no channel, the empty state has the one primary action. */}
                    {can.manage && channels.length > 0 && addButton}
                </div>

                {channels.some((channel) => channel.type === 'email') && (
                    <MailLoggingBanner />
                )}

                {newSecret && (
                    <Banner
                        variant="success"
                        title="Copy the signing secret now."
                        action={
                            <Button
                                variant="outline"
                                size="sm"
                                onClick={() => setNewSecret(null)}
                            >
                                Done
                            </Button>
                        }
                    >
                        <div className="flex flex-col gap-2">
                            <p>
                                rustybar shows it one time. To get a new secret,
                                edit the channel and make a new signing secret.
                            </p>
                            <CopyField
                                value={newSecret}
                                label="Copy the signing secret"
                            />
                        </div>
                    </Banner>
                )}

                {channels.length > 0 ? (
                    <ChannelList
                        channels={channels}
                        canManage={can.manage}
                        actions={(channel) => (
                            <TestChannelButton channel={channel} />
                        )}
                        onEdit={openForm}
                        onDelete={(channel) =>
                            setDeleting({ open: true, channel })
                        }
                    />
                ) : can.manage ? (
                    <EmptyState
                        title="No notification channels."
                        description="Add an email address, a Slack or Discord webhook, or your own webhook."
                        action={addButton}
                    />
                ) : (
                    <EmptyState
                        variant="permission"
                        title="No notification channels."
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
                    />
                    <DeleteChannelDialog
                        open={deleting.open}
                        onOpenChange={(open) =>
                            setDeleting((current) => ({ ...current, open }))
                        }
                        channel={deleting.channel}
                        fallbackFocus={heading}
                    />
                </>
            )}
        </AppLayout>
    );
}
