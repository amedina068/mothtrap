import { Head, Link, usePage } from '@inertiajs/react';
import { CircleCheck, CirclePause } from 'lucide-react';
import type { ReactNode } from 'react';
import { useRef, useState } from 'react';

import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';
import { Time } from '@/components/common/Time';
import { CodeBlock } from '@/components/setup/CodeBlock';
import { SdkSnippetTabs } from '@/components/setup/SdkSnippetTabs';
import { SecretField } from '@/components/setup/SecretField';
import { Button } from '@/components/ui/button';
import { useLivePoll } from '@/hooks/use-live-poll';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { cn } from '@/lib/utils';
import {
    firstEvent as firstEventRoute,
    index as projectsIndex,
} from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import { index as keysIndex, store as storeKey } from '@/routes/projects/keys';
import type { ServerToken } from '@/types/projects';
import type {
    FirstEvent as FirstEventData,
    ProjectConnection,
    SdkGroup,
    TestEvent,
} from '@/types/sdk-snippets';

type FirstEventProps = {
    project: { id: number; name: string };
    connection: ProjectConnection;
    snippets: { groups: SdkGroup[]; test_event: TestEvent };
    firstEvent: FirstEventData | null;
    /** Null when the project has no active post_client_item token. */
    client_token: string | null;
    can: { manageKeys: boolean };
};

const POLL_ONLY = ['firstEvent'];
const POLL_SECONDS = 3;

/**
 * The live status of the page. The `role="status"` element stays in place
 * in every state, so a screen reader announces each change politely.
 */
function LiveStatus({ firstEvent }: { firstEvent: FirstEventData | null }) {
    const live = useLivePoll({
        only: POLL_ONLY,
        intervalMs: POLL_SECONDS * 1000,
        enabled: firstEvent === null,
    });
    const state = firstEvent
        ? 'received'
        : live.status === 'error'
          ? 'paused'
          : 'waiting';

    let icon: ReactNode;
    let title: string;
    let body: ReactNode;
    let action: ReactNode = null;

    if (firstEvent) {
        icon = (
            <CircleCheck aria-hidden className="size-5 shrink-0 text-success" />
        );
        title = 'First event received';
        body = (
            <>
                <p
                    title={firstEvent.title ?? undefined}
                    className="truncate font-mono text-[0.8125rem] text-foreground"
                >
                    {firstEvent.title ?? 'Untitled event'}
                </p>
                <p className="text-body sm:text-sm">
                    Received{' '}
                    <Time
                        value={firstEvent.received_at}
                        className="text-foreground"
                    />
                </p>
            </>
        );
        action = (
            <Button asChild>
                <Link href={firstEvent.issue_url}>Open the issue</Link>
            </Button>
        );
    } else if (state === 'paused') {
        icon = (
            <CirclePause aria-hidden className="size-5 shrink-0 text-warning" />
        );
        title = 'Live updates paused.';
        body = (
            <p className="text-foreground sm:text-sm">
                The last check failed. Check the connection, then resume the
                updates.
            </p>
        );
        action = (
            <Button variant="outline" onClick={live.resume}>
                Resume updates
            </Button>
        );
    } else {
        icon = (
            <span aria-hidden className="relative flex size-2.5 shrink-0">
                <span className="absolute inline-flex size-full animate-ping rounded-full bg-warning opacity-60 motion-reduce:animate-none" />
                <span className="relative inline-flex size-2.5 rounded-full bg-warning" />
            </span>
        );
        title = 'Waiting for the first event';
        body = (
            <p className="text-body sm:text-sm">
                The page checks every {POLL_SECONDS} seconds. Keep the page open
                while you install an SDK or run the test command.
            </p>
        );
    }

    return (
        <section
            className={cn(
                'flex flex-wrap items-center gap-x-3 gap-y-4 rounded-xl p-5',
                state === 'received' && 'bg-success/10',
                state === 'paused' && 'bg-warning/10',
                state === 'waiting' && 'border border-dashed border-input',
            )}
        >
            {icon}
            <div role="status" className="flex min-w-48 flex-1 flex-col gap-1">
                <h2 className="text-base font-semibold text-foreground">
                    {title}
                </h2>
                {body}
            </div>
            {action}
        </section>
    );
}

function Section({
    title,
    description,
    children,
}: {
    title: string;
    description: string;
    children: ReactNode;
}) {
    return (
        <section className="flex min-w-0 flex-col gap-4">
            <div className="flex flex-col gap-1">
                <h2 className="text-base font-semibold text-foreground">
                    {title}
                </h2>
                <p className="text-muted-foreground sm:text-sm">
                    {description}
                </p>
            </div>
            {children}
        </section>
    );
}

/** The `server_token` flash of a new project, or null. */
function flashedServerKey(
    flash: Record<string, unknown> | undefined,
): ServerToken | null {
    const value = flash?.server_token as ServerToken | undefined;

    return typeof value?.value === 'string' ? value : null;
}

export default function FirstEvent({
    project,
    connection,
    snippets,
    firstEvent,
    client_token: clientToken,
    can,
}: FirstEventProps) {
    const { run, processing } = useMutation();
    const heading = useRef<HTMLHeadingElement>(null);
    const { flash } = usePage();
    // The create of the project flashes its new server key one time. The
    // live poll reloads the page, so the page keeps the key in its state.
    const [serverKey, setServerKey] = useState(() =>
        flashedServerKey(flash as Record<string, unknown> | undefined),
    );
    const title = `Send the first event to ${project.name}`;

    const createBrowserToken = () =>
        run('browser-token', storeKey(project.id), {
            data: {
                name: 'Browser token',
                kind: 'rollbar',
                scope: 'post_client_item',
            },
        });

    return (
        <AppLayout
            breadcrumbs={[
                { title: 'Projects', href: projectsIndex() },
                { title: project.name, href: issuesIndex(project.id) },
                { title: 'Setup guide', href: firstEventRoute(project.id) },
            ]}
        >
            <Head title={title} />

            <div className="flex max-w-2xl flex-col gap-8">
                <div className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold break-words outline-none"
                    >
                        {title}
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        rustybar accepts the official Sentry and Rollbar SDKs.
                        Install an SDK in your app and set the DSN or the
                        Rollbar endpoint. This page shows the event when it
                        arrives.
                    </p>
                </div>

                {serverKey && (
                    <OneTimeSecretBanner
                        title={`Copy the server key ${serverKey.name} now.`}
                        hint="A rustybar SDK sends with it from the back end (RUSTYBAR_KEY). To get a new value, rotate the key on the keys page."
                        copyLabel="Copy the server key"
                        value={serverKey.value}
                        onDone={() => setServerKey(null)}
                        focusAfterDone={heading}
                    />
                )}

                <LiveStatus firstEvent={firstEvent} />

                <Section
                    title="Connection details"
                    description="A Sentry SDK needs the DSN. A Rollbar SDK needs a token and the endpoint. A browser app uses the browser token."
                >
                    <div className="flex flex-col gap-6">
                        <SecretField
                            label="Sentry DSN"
                            hint="Sentry SDKs"
                            value={connection.dsn}
                            missing="This project has no active Sentry key."
                        />
                        <SecretField
                            label="Rollbar browser token"
                            hint="rollbar.js, post_client_item"
                            value={clientToken}
                            missing={
                                <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                                    <p>
                                        This project has no browser token. The
                                        browser snippets show a placeholder.
                                        {!can.manageKeys &&
                                            ' An owner or an admin can create one.'}
                                    </p>
                                    {can.manageKeys && (
                                        <Button
                                            variant="outline"
                                            size="sm"
                                            loading={processing(
                                                'browser-token',
                                            )}
                                            onClick={createBrowserToken}
                                        >
                                            Create browser token
                                        </Button>
                                    )}
                                </div>
                            }
                        />
                        <SecretField
                            label="Rollbar server token"
                            hint="rollbar-php, pyrollbar, post_server_item"
                            value={null}
                            missing={
                                <p>
                                    The server snippets show a placeholder. Copy
                                    the server token on the{' '}
                                    <Link
                                        href={keysIndex(project.id)}
                                        className="rounded-sm font-medium text-primary underline underline-offset-4 focus-ring"
                                    >
                                        keys page
                                    </Link>
                                    .
                                    {!can.manageKeys &&
                                        ' Only an owner or an admin can see it.'}
                                </p>
                            }
                        />
                        <SecretField
                            label="Rollbar endpoint"
                            hint="rollbar-php, pyrollbar"
                            value={connection.rollbar.endpoint}
                        />
                        <SecretField
                            label="Rollbar item URL"
                            hint="rollbar.js"
                            value={connection.rollbar.item_url}
                        />
                    </div>
                </Section>

                <Section
                    title={snippets.test_event.title}
                    description={`${snippets.test_event.description} Run it in a terminal that can reach this server.`}
                >
                    <CodeBlock
                        code={snippets.test_event.code}
                        language={snippets.test_event.language}
                        label="Test command"
                        copyLabel="Copy the test command"
                    />
                </Section>

                <Section
                    title="Install an SDK"
                    description="The snippets use the values of this project."
                >
                    <SdkSnippetTabs groups={snippets.groups} />
                </Section>
            </div>
        </AppLayout>
    );
}
