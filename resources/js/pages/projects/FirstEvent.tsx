import { Head, Link, usePage } from '@inertiajs/react';
import { CircleCheck, CirclePause } from 'lucide-react';
import type { ReactNode } from 'react';
import { useEffect, useRef, useState } from 'react';

import { Time } from '@/components/common/Time';
import { AlertsStep } from '@/components/setup/AlertsStep';
import { SdkSnippets } from '@/components/setup/SdkSnippetTabs';
import type { ErrorState } from '@/components/setup/TestResult';
import { Button } from '@/components/ui/button';
import { useLivePoll, type LivePoll } from '@/hooks/use-live-poll';
import { useMutation } from '@/hooks/use-mutation';
import AppLayout from '@/layouts/AppLayout';
import { flashedServerKey } from '@/lib/server-key';
import { cn } from '@/lib/utils';
import { index as agentsIndex } from '@/routes/agents';
import {
    firstEvent as firstEventRoute,
    index as projectsIndex,
} from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import { store as makeServerKey } from '@/routes/projects/keys';
import type { ProjectAlerts } from '@/types/channels';
import type {
    FirstEvent as FirstEventData,
    ProjectConnection,
    SdkGroup,
    TestEvent,
} from '@/types/sdk-snippets';

type FirstEventProps = {
    project: { id: number; name: string; platform: string | null };
    connection: ProjectConnection;
    snippets: { groups: SdkGroup[]; test_event: TestEvent };
    firstEvent: FirstEventData | null;
    alerts: ProjectAlerts;
    can: { manageKeys: boolean };
};

const POLL_ONLY = ['firstEvent'];
const POLL_SECONDS = 3;
/** After this time with no error, the page says what to check. */
const LATE_MS = 60_000;

/**
 * The live status of the page. The `role="status"` element stays in place
 * in every state, so a screen reader announces each change politely.
 */
function LiveStatus({
    firstEvent,
    state,
    resume,
}: {
    firstEvent: FirstEventData | null;
    state: ErrorState['status'];
    resume: LivePoll['resume'];
}) {
    // A person can delete all the issues, and then the next event is not the
    // first one.
    const next = usePage().props.workspace?.project?.had_issue
        ? 'next'
        : 'first';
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
            <Button variant="outline" onClick={resume}>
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
        title = `Waiting for the ${next} event`;
        body = (
            <p className="text-body sm:text-sm">
                This page shows the {next} error when it arrives.
            </p>
        );
    }

    return (
        <section
            className={cn(
                'flex flex-wrap items-center gap-x-3 gap-y-4 rounded-xl p-5',
                state === 'received' && 'bg-success/10',
                state === 'paused' && 'bg-warning/10',
                state === 'waiting' && 'bg-muted/60',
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
    description?: string;
    children: ReactNode;
}) {
    return (
        <section className="flex min-w-0 flex-col gap-4">
            <div className="flex flex-col gap-1">
                <h2 className="text-base font-semibold text-foreground">
                    {title}
                </h2>
                {description && (
                    <p className="text-muted-foreground sm:text-sm">
                        {description}
                    </p>
                )}
            </div>
            {children}
        </section>
    );
}

export default function FirstEvent({
    project,
    connection,
    snippets,
    firstEvent,
    alerts,
    can,
}: FirstEventProps) {
    const { flash } = usePage();
    const { run, processing } = useMutation();
    // The server flashes a new server key one time. The live poll reloads
    // the page, so the page keeps the key in its state. No storage has it.
    const [serverKey, setServerKey] = useState(() =>
        flashedServerKey(flash, project.id),
    );
    const live = useLivePoll({
        only: POLL_ONLY,
        intervalMs: POLL_SECONDS * 1000,
        enabled: firstEvent === null,
    });
    const status = firstEvent
        ? 'received'
        : live.status === 'error'
          ? 'paused'
          : 'waiting';
    const [late, setLate] = useState(false);
    const keyNote = useRef<HTMLParagraphElement>(null);
    const made = useRef(false);

    useEffect(() => {
        const timer = setTimeout(() => setLate(true), LATE_MS);

        return () => clearTimeout(timer);
    }, []);

    // The new key removes its button, so the text of the key gets the focus.
    useEffect(() => {
        if (serverKey && made.current) {
            made.current = false;
            keyNote.current?.focus();
        }
    }, [serverKey]);

    function makeKey(): void {
        run('make-key', makeServerKey(project.id), {
            preserveState: true,
            onFlash: (next) => {
                const key = flashedServerKey(next, project.id);

                if (key) {
                    made.current = true;
                    setServerKey(key);
                }
            },
        });
    }

    const title = `Send the first event to ${project.name}`;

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
                    <h1 className="text-xl font-semibold break-words">
                        {title}
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Choose your app, then do its steps.
                    </p>
                </div>

                <LiveStatus
                    firstEvent={firstEvent}
                    state={status}
                    resume={live.resume}
                />

                <Section title="What is your app?">
                    <SdkSnippets
                        projectId={project.id}
                        groups={snippets.groups}
                        testEvent={snippets.test_event}
                        connection={connection}
                        platform={project.platform}
                        serverKey={serverKey?.value ?? null}
                        keyNote={keyNote}
                        canManageKeys={can.manageKeys}
                        makingKey={processing('make-key')}
                        onMakeKey={makeKey}
                        firstError={{
                            status,
                            issueUrl: firstEvent?.issue_url ?? null,
                            late,
                        }}
                    />
                </Section>

                <Section
                    title="Where do alerts go?"
                    description="Mothtrap sends a message when a new error starts, and when a resolved error comes back."
                >
                    <AlertsStep
                        project={project}
                        alerts={alerts}
                        // The channels and the keys need the same role.
                        canManage={can.manageKeys}
                    />
                </Section>

                {firstEvent && (
                    <Section
                        title="Do you use an AI agent?"
                        description="Claude Code, Codex or Cursor can read the errors of all your projects and help you to correct them."
                    >
                        <div>
                            <Button asChild variant="outline">
                                <Link href={agentsIndex()}>
                                    Connect an AI agent
                                </Link>
                            </Button>
                        </div>
                    </Section>
                )}
            </div>
        </AppLayout>
    );
}
