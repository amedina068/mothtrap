import { useForm, usePage } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';
import { useRef, useState } from 'react';

import { ChannelLine } from '@/components/channels/ChannelLine';
import { Field } from '@/components/common/Field';
import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import { useSaveFailure } from '@/hooks/use-request-failure';
import {
    CHANNEL_BUTTON_CLASS,
    detectChannel,
    projectChannelName,
} from '@/lib/channels';
import { cn } from '@/lib/utils';
import { store } from '@/routes/channels';
import { join } from '@/routes/projects/channels';
import type { ChannelChoice, ProjectAlerts } from '@/types/channels';

type ChooseChannelProps = {
    project: { id: number; name: string };
    alerts: ProjectAlerts;
    /** The style of the choice. The new signing secret is not in it. */
    className?: string;
    /** A text next to the button of the new channel. */
    note?: ReactNode;
    /** False when the page has another primary button. */
    primary?: boolean;
    /** A save removes the choice, so give the focus to a part that stays. */
    onSaved: () => void;
};

/** Two channels can look the same, so this text separates them. */
function usedBy({ used_by }: ChannelChoice): string {
    if (!used_by) {
        return 'Not used yet';
    }

    const { project, more } = used_by;

    return more > 0
        ? `Used by ${project} and ${more} more ${more === 1 ? 'project' : 'projects'}`
        : `Used by ${project}`;
}

/**
 * Gives a channel to the rules of a project whose alerts reach no one. It
 * lists the channels of the organization, each with one button, and has one
 * field for an email address, a webhook URL or a PagerDuty integration key.
 * Keep it on the page also when
 * each rule has a channel, because it shows a new signing secret one time.
 * Only an admin or an owner can use it.
 */
export function ChooseChannel({
    project,
    alerts,
    className,
    note,
    primary = true,
    onSaved,
}: ChooseChannelProps) {
    const mailWorks = !usePage().props.mail_health;
    const form = useForm({ target: '' });
    const { failure, clear, handlers } = useSaveFailure();
    const { run, processing } = useMutation();
    const [problem, setProblem] = useState<string>();
    // A new signing secret from the flash. It is not in the props.
    const [secret, setSecret] = useState<string | null>(null);
    const field = useRef<HTMLInputElement>(null);
    const root = useRef<HTMLDivElement>(null);
    const errors = form.errors as Record<string, string | undefined>;

    function refuse(message: string): void {
        setProblem(message);
        field.current?.focus();
    }

    function save(event: FormEvent): void {
        event.preventDefault();
        clear();

        const channel = detectChannel(form.data.target);

        if (channel === null) {
            refuse(
                mailWorks
                    ? 'Enter an email address, a webhook URL that starts with https://, or a PagerDuty integration key.'
                    : 'Enter a webhook URL that starts with https://, or a PagerDuty integration key.',
            );

            return;
        }

        if (channel.type === 'email' && !mailWorks) {
            refuse('This server does not send email. Enter a webhook URL.');

            return;
        }

        form.transform(() => ({
            ...channel,
            name: projectChannelName(channel.name, project.name),
            project_id: project.id,
        }));
        form.submit(store(), {
            preserveScroll: true,
            onFlash: (flash) => {
                const value = (flash as Record<string, unknown>).channel_secret;

                if (typeof value === 'string') {
                    setSecret(value);
                }
            },
            onSuccess: () => {
                form.reset();
                onSaved();
            },
            onError: () => field.current?.focus(),
            ...handlers,
        });
    }

    if (!alerts.silent && !secret) {
        return null;
    }

    return (
        <div
            ref={root}
            tabIndex={-1}
            className="flex flex-col gap-4 outline-none"
        >
            {secret && (
                <OneTimeSecretBanner
                    title="Copy the signing secret now."
                    hint="To get a new secret, edit the channel and make a new signing secret."
                    copyLabel="Copy the signing secret"
                    value={secret}
                    onDone={() => {
                        setSecret(null);
                        onSaved();
                    }}
                    focusAfterDone={root}
                />
            )}
            {alerts.silent && (
                <div className={cn('flex flex-col gap-6', className)}>
                    {alerts.choices.length > 0 && (
                        <div className="flex flex-col gap-3">
                            <p className="text-body sm:text-sm">
                                Choose a channel of this organization, or add a
                                new one.
                            </p>
                            <ul
                                aria-label="The channels of the organization"
                                className="flex flex-col gap-4"
                            >
                                {alerts.choices.map((channel) => (
                                    <li key={channel.id}>
                                        <ChannelLine
                                            channel={channel}
                                            note={usedBy(channel)}
                                            action={
                                                <Button
                                                    size="sm"
                                                    variant="outline"
                                                    aria-label={`Use ${channel.name}. ${usedBy(channel)}.`}
                                                    className={cn(
                                                        CHANNEL_BUTTON_CLASS,
                                                        'max-w-full',
                                                    )}
                                                    loading={processing(
                                                        `use-${channel.id}`,
                                                    )}
                                                    onClick={() =>
                                                        run(
                                                            `use-${channel.id}`,
                                                            join({
                                                                project:
                                                                    project.id,
                                                                channel:
                                                                    channel.id,
                                                            }),
                                                            {
                                                                preserveState: true,
                                                                onSuccess:
                                                                    onSaved,
                                                            },
                                                        )
                                                    }
                                                >
                                                    <span className="truncate">
                                                        Use {channel.name}
                                                    </span>
                                                </Button>
                                            }
                                        />
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}
                    <form
                        noValidate
                        className="flex flex-col gap-4"
                        onSubmit={save}
                    >
                        <SaveFailureBanner
                            title="The channel was not saved."
                            failure={failure}
                            processing={form.processing}
                        />
                        <Field
                            ref={field}
                            name="target"
                            id="alerts-target"
                            label={
                                mailWorks
                                    ? 'Email address, or Slack, Teams, Google Chat, Discord or other webhook URL'
                                    : 'Slack, Teams, Google Chat, Discord or other webhook URL'
                            }
                            required
                            autoComplete="off"
                            autoCapitalize="none"
                            spellCheck={false}
                            hint={
                                mailWorks ? (
                                    'For PagerDuty, paste the integration key of a service.'
                                ) : (
                                    <>
                                        For PagerDuty, paste the integration key
                                        of a service. This server does not send
                                        email. To turn email on, set{' '}
                                        <code>MAIL_FROM_ADDRESS</code> and{' '}
                                        <code>MAIL_MAILER</code> to{' '}
                                        <code>ses</code> or <code>resend</code>.
                                    </>
                                )
                            }
                            error={
                                problem ??
                                errors.address ??
                                errors.url ??
                                errors.routing_key ??
                                errors.name ??
                                errors.type
                            }
                            value={form.data.target}
                            onChange={(event) => {
                                setProblem(undefined);
                                form.setData('target', event.target.value);
                            }}
                        />
                        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                            <Button
                                type="submit"
                                variant={primary ? 'default' : 'outline'}
                                loading={form.processing}
                            >
                                Add the channel
                            </Button>
                            {note}
                        </div>
                    </form>
                </div>
            )}
        </div>
    );
}
