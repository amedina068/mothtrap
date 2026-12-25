import { Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { useRef, useState } from 'react';

import { TestChannelButton } from '@/components/channels/TestChannelButton';
import { Field } from '@/components/common/Field';
import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { channelTypeLabel, detectChannel } from '@/lib/channels';
import { index as channelsIndex, store } from '@/routes/channels';
import { index as alertsIndex } from '@/routes/projects/alerts';
import type { ProjectAlerts } from '@/types/channels';

const LINK_CLASS =
    'rounded-sm font-medium text-primary underline underline-offset-4 focus-ring';

type AlertsStepProps = {
    projectId: number;
    alerts: ProjectAlerts;
    /** Only an admin or an owner can add a channel. */
    canManage: boolean;
};

/**
 * The step "Where do alerts go?" of the setup guide. With no channel, it has
 * one field for an email address or a webhook URL. Then it shows the
 * channels of the project, each with a test button.
 */
export function AlertsStep({ projectId, alerts, canManage }: AlertsStepProps) {
    const mailWorks = !usePage().props.mail_health;
    const form = useForm({ target: '' });
    const { failure, clear, handlers } = useSaveFailure();
    const [problem, setProblem] = useState<string>();
    // A new signing secret from the flash. It is not in the props.
    const [secret, setSecret] = useState<string | null>(null);
    const field = useRef<HTMLInputElement>(null);
    const step = useRef<HTMLDivElement>(null);
    // The save removes the form, so the list of the channels gets the focus.
    const saved = useRef(false);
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
                    ? 'Enter an email address, or a webhook URL that starts with https://.'
                    : 'Enter a webhook URL that starts with https://.',
            );

            return;
        }

        if (channel.type === 'email' && !mailWorks) {
            refuse('This server does not send email. Enter a webhook URL.');

            return;
        }

        form.transform(() => ({ ...channel, project_id: projectId }));
        form.submit(store(), {
            preserveScroll: true,
            onFlash: (flash) => {
                const value = (flash as Record<string, unknown>).channel_secret;

                if (typeof value === 'string') {
                    setSecret(value);
                }
            },
            onSuccess: () => {
                saved.current = true;
                form.reset();
            },
            onError: () => field.current?.focus(),
            ...handlers,
        });
    }

    let content;

    if (alerts.channels.length > 0) {
        content = (
            <ul
                aria-label="The channels of the alerts"
                tabIndex={-1}
                ref={(list) => {
                    if (list && saved.current) {
                        saved.current = false;
                        list.focus();
                    }
                }}
                className="flex flex-col gap-4 outline-none"
            >
                {alerts.channels.map((channel) => (
                    <li key={channel.id} className="flex flex-col gap-2">
                        <div className="flex flex-wrap items-center justify-between gap-3">
                            <div className="flex min-w-0 flex-col gap-1">
                                <div className="flex flex-wrap items-center gap-2">
                                    <span className="font-medium break-all sm:text-sm">
                                        {channel.name}
                                    </span>
                                    <Badge variant="secondary">
                                        {channelTypeLabel(channel.type)}
                                    </Badge>
                                    {!channel.is_active && (
                                        <Badge
                                            variant="warning"
                                            className="inset-ring-0"
                                        >
                                            Paused
                                        </Badge>
                                    )}
                                </div>
                                {channel.target !== channel.name && (
                                    <p className="font-mono text-[0.8125rem] break-all text-body">
                                        {channel.target}
                                    </p>
                                )}
                            </div>
                            {canManage && (
                                <TestChannelButton channel={channel} />
                            )}
                        </div>
                        {channel.last_error && (
                            <p className="rounded-lg bg-destructive/10 px-3 py-2 text-foreground sm:text-sm">
                                The last send failed. {channel.last_error}
                            </p>
                        )}
                    </li>
                ))}
            </ul>
        );
    } else if (!alerts.has_active_rule) {
        content = (
            <p className="text-body sm:text-sm">
                This project has no active alert rule, so it sends no alert.{' '}
                <Link href={alertsIndex(projectId)} className={LINK_CLASS}>
                    Open the alert rules
                </Link>
            </p>
        );
    } else if (!canManage) {
        content = (
            <p className="text-body sm:text-sm">
                No one gets the alerts of this project. Ask an admin to add a
                channel.
            </p>
        );
    } else {
        content = (
            <form noValidate className="flex flex-col gap-4" onSubmit={save}>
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
                            ? 'Email address, or Slack or Discord webhook URL'
                            : 'Slack or Discord webhook URL'
                    }
                    required
                    autoComplete="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    hint={
                        mailWorks ? undefined : (
                            <>
                                This server does not send email. To turn email
                                on, set <code>MAIL_MAILER=smtp</code>,{' '}
                                <code>MAIL_HOST</code> and{' '}
                                <code>MAIL_FROM_ADDRESS</code>.
                            </>
                        )
                    }
                    error={
                        problem ??
                        errors.address ??
                        errors.url ??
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
                    <Button type="submit" loading={form.processing}>
                        Add the channel
                    </Button>
                    <p className="text-muted-foreground sm:text-sm">
                        You can skip this step and add a channel later on the{' '}
                        <Link href={channelsIndex()} className={LINK_CLASS}>
                            channels page
                        </Link>
                        .
                    </p>
                </div>
            </form>
        );
    }

    return (
        <div
            ref={step}
            tabIndex={-1}
            className="flex flex-col gap-4 outline-none"
        >
            {secret && (
                <OneTimeSecretBanner
                    title="Copy the signing secret now."
                    hint="To get a new secret, edit the channel and make a new signing secret."
                    copyLabel="Copy the signing secret"
                    value={secret}
                    onDone={() => setSecret(null)}
                    focusAfterDone={step}
                />
            )}
            {content}
        </div>
    );
}
