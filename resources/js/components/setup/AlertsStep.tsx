import { Link } from '@inertiajs/react';
import { useReducer, useRef } from 'react';

import { ChooseChannel } from '@/components/alerts/ChooseChannel';
import { NobodyBanner } from '@/components/alerts/NobodyBanner';
import { ChannelLine } from '@/components/channels/ChannelLine';
import { TestChannelButton } from '@/components/channels/TestChannelButton';
import { index as alertsIndex } from '@/routes/projects/alerts';
import type { ProjectAlerts, SilentAlerts } from '@/types/channels';

const LINK_CLASS =
    'rounded-sm font-medium text-primary underline underline-offset-4 focus-ring';

type AlertsStepProps = {
    project: { id: number; name: string };
    alerts: ProjectAlerts;
    /** Only an admin or an owner can add a channel. */
    canManage: boolean;
};

function neverChosen({ every, paused, no_email }: SilentAlerts): boolean {
    return every && paused.length === 0 && no_email.length === 0;
}

/**
 * The step "Where do alerts go?" of the setup guide. It shows the channels
 * of the project, each with a test button. If the alerts of a rule reach no
 * one, it asks for a channel.
 */
export function AlertsStep({ project, alerts, canManage }: AlertsStepProps) {
    // The save removes the form, so the list of the channels gets the focus
    // when it is on the page.
    const saved = useRef(false);
    const [, render] = useReducer((count: number) => count + 1, 0);

    return (
        <div className="flex flex-col gap-4">
            {alerts.channels.length > 0 && (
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
                            <ChannelLine
                                channel={channel}
                                action={
                                    canManage && (
                                        <TestChannelButton
                                            channel={channel}
                                            projectId={project.id}
                                        />
                                    )
                                }
                            />
                            {channel.last_error && (
                                <p className="rounded-lg bg-destructive/10 px-3 py-2 wrap-anywhere text-foreground sm:text-sm">
                                    The last send failed. {channel.last_error}
                                </p>
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {!alerts.has_active_rule && (
                <p className="text-body sm:text-sm">
                    This project has no active alert rule, so it sends no alert.{' '}
                    <Link href={alertsIndex(project.id)} className={LINK_CLASS}>
                        Open the alert rules
                    </Link>
                </p>
            )}
            {/* With no channel, the question of the step is enough for an admin. */}
            {alerts.silent && (!canManage || !neverChosen(alerts.silent)) && (
                <NobodyBanner
                    project={project}
                    silent={alerts.silent}
                    canManage={canManage}
                />
            )}
            {canManage && (
                <ChooseChannel
                    project={project}
                    alerts={alerts}
                    primary={false}
                    note={
                        <p className="text-muted-foreground sm:text-sm">
                            You can skip this step and choose a channel later in
                            the{' '}
                            <Link
                                href={alertsIndex(project.id)}
                                className={LINK_CLASS}
                            >
                                alert rules
                            </Link>
                            .
                        </p>
                    }
                    onSaved={() => {
                        saved.current = true;
                        render();
                    }}
                />
            )}
        </div>
    );
}
