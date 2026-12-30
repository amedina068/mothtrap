import type { UrlMethodPair } from '@inertiajs/core';
import type { ReactNode, RefObject } from 'react';
import { useId } from 'react';

import { Banner } from '@/components/common/Banner';
import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { EmptyState } from '@/components/common/EmptyState';
import { Button } from '@/components/ui/button';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';

/** What the page shows about a tracker that the organization connected. */
export type TrackerConnection = {
    workspace: string;
    /** The last 4 characters of the key. */
    secretLast4: string;
    /** For example "Linear shows Ana Ruiz as the author of each ticket." */
    author: string | null;
    /** For example "New tickets go to Engineering (ENG)." */
    destination: string;
    /** Set when the tracker refused the key, or when APP_KEY cannot read it. */
    lastError: string | null;
};

type TrackerSectionProps = {
    /** The name of the tracker, for example "Linear". */
    name: string;
    /** The word of the tracker for its secret. */
    secretNoun: 'key' | 'token';
    description: string;
    connection: TrackerConnection | null;
    canConnect: boolean;
    connectForm: ReactNode;
    settingsForm: ReactNode;
    removeRoute: () => UrlMethodPair;
    /** The element that gets the focus after the removal dialog closes. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/**
 * One tracker that an organization connects with a key: the workspace, the
 * last 4 characters of the key and the place of new tickets. An owner or an
 * admin connects the tracker, changes its settings and removes the
 * connection. A member sees the state only.
 */
export function TrackerSection({
    name,
    secretNoun,
    description,
    connection,
    canConnect,
    connectForm,
    settingsForm,
    removeRoute,
    fallbackFocus,
}: TrackerSectionProps) {
    const headingId = useId();
    const removal = useConfirmRemoval<TrackerConnection>(removeRoute);
    const secretLabel = secretNoun === 'key' ? 'Key' : 'Token';

    return (
        <section aria-labelledby={headingId} className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
                <h2 id={headingId} className="text-base font-semibold">
                    {name}
                </h2>
                <p className="text-muted-foreground sm:text-sm">
                    {description}
                </p>
            </div>

            {connection === null &&
                (canConnect ? (
                    connectForm
                ) : (
                    <EmptyState
                        variant="permission"
                        title={`${name} is not connected.`}
                        description={`Ask an admin of the organization to connect ${name}.`}
                    />
                ))}

            {connection !== null && (
                <div className="flex flex-col gap-6 rounded-xl bg-card p-4 shadow-sm ring-1 ring-edge">
                    <div className="flex flex-wrap items-start justify-between gap-4">
                        <div className="flex min-w-0 flex-col gap-1">
                            <h3 className="font-medium wrap-anywhere">
                                {connection.workspace}
                            </h3>
                            <p className="text-sm text-muted-foreground">
                                {secretLabel} ending in{' '}
                                <span className="font-mono">
                                    {connection.secretLast4}
                                </span>
                                {connection.author && `. ${connection.author}`}
                            </p>
                            <p className="text-sm text-muted-foreground">
                                {connection.destination}
                            </p>
                        </div>
                        {canConnect && (
                            <Button
                                size="sm"
                                variant="outline"
                                onClick={() => removal.ask(connection)}
                            >
                                Remove {name}
                            </Button>
                        )}
                    </div>
                    {connection.lastError && (
                        <Banner
                            variant="destructive"
                            title={`Reconnect ${name}`}
                        >
                            {canConnect
                                ? `${connection.lastError} Paste a new ${secretNoun}, then save.`
                                : `${connection.lastError} Ask an admin of the organization to reconnect ${name}.`}
                        </Banner>
                    )}
                    {canConnect && settingsForm}
                </div>
            )}

            <ConfirmDialog
                {...removal.dialog}
                fallbackFocus={fallbackFocus}
                title={`Remove the ${name} workspace ${removal.target?.workspace ?? ''}?`}
                description={`Mothtrap deletes the stored ${secretNoun}. The tickets stay in ${name}, and their links stay on the issues.`}
                confirmLabel={`Remove ${name}`}
            />
        </section>
    );
}
