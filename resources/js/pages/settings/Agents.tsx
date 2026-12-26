import { Head, Link } from '@inertiajs/react';
import { CircleCheck, KeyRound } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';

import { Time } from '@/components/common/Time';
import { Section } from '@/components/projects/settings/Section';
import { CodeBlock } from '@/components/setup/CodeBlock';
import { StepText } from '@/components/setup/StepText';
import { Button } from '@/components/ui/button';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useLivePoll, type LivePoll } from '@/hooks/use-live-poll';
import { useMutation } from '@/hooks/use-mutation';
import SettingsLayout from '@/layouts/SettingsLayout';
import { expiryLabel } from '@/lib/api-tokens';
import { store } from '@/routes/agents';
import { index as tokensIndex } from '@/routes/tokens';

type Step = {
    /** Text with code between backticks. */
    title: string;
    language: string;
    code: string;
    note: string | null;
};

type Client = { id: string; name: string; steps: Step[] };

/** A token for an agent. The props never hold its value. */
type Agent = { id: number; name: string; last_used_at: string | null };

/** A new token from the `api_token` flash. It shows one time. */
type NewToken = { id: number; name: string; value: string };

type AgentsProps = {
    clients: Client[];
    firstPrompt: string;
    /** The text in a command that the page replaces with a new token. */
    tokenPlace: string;
    /** The expiry of a new token, for example "90d". */
    expiry: string;
    agents: Agent[];
};

const LINK_CLASS =
    'rounded-sm font-medium text-primary underline underline-offset-4 focus-ring';
/** A long command wraps, so a person can read all of it before the copy. */
const CODE_CLASS = 'w-full [&_pre]:wrap-anywhere [&_pre]:whitespace-pre-wrap';
const POLL_ONLY = ['agents'];
const POLL_MS = 3000;

/** One numbered step: a text, and what to copy or to click. */
function StepItem({
    number,
    title,
    children,
}: {
    number: number;
    title: string;
    children: ReactNode;
}) {
    return (
        <li className="grid grid-cols-[1.5rem_minmax(0,1fr)] gap-x-3 gap-y-3">
            <span
                aria-hidden
                className="flex size-6 items-center justify-center rounded-full bg-muted font-mono text-xs text-muted-foreground"
            >
                {number}
            </span>
            <p className="self-center break-words text-foreground sm:text-sm">
                <StepText text={title} />
            </p>
            <div className="col-span-2 flex min-w-0 flex-col items-start gap-3 sm:col-span-1 sm:col-start-2">
                {children}
            </div>
        </li>
    );
}

/**
 * Says whether the agent used the new token. The element stays in place, so
 * a screen reader announces the change.
 */
function ConnectionStatus({
    token,
    lastUsedAt,
    live,
}: {
    token: NewToken | null;
    lastUsedAt: string | null;
    live: LivePoll;
}) {
    let content: ReactNode = null;

    if (token && lastUsedAt) {
        content = (
            <p className="flex items-center gap-2">
                <CircleCheck
                    aria-hidden
                    className="size-4 shrink-0 text-success"
                />
                <span>
                    Connected. The agent used the token{' '}
                    <Time value={lastUsedAt} />.
                </span>
            </p>
        );
    } else if (token && live.status === 'error') {
        content = (
            <p>The last check failed, so this page stopped its checks.</p>
        );
    } else if (token) {
        content = (
            <p className="flex items-start gap-2">
                <span
                    aria-hidden
                    className="mx-0.5 mt-1.5 size-2.5 shrink-0 rounded-full bg-warning"
                />
                <span>
                    Mothtrap waits for the agent. Start a new session of the
                    agent, because it reads its MCP servers at the start.
                </span>
            </p>
        );
    }

    return (
        <>
            <div role="status" className="text-body sm:text-sm">
                {content}
            </div>
            {token && !lastUsedAt && live.status === 'error' && (
                <Button variant="outline" size="sm" onClick={live.resume}>
                    Check again
                </Button>
            )}
        </>
    );
}

/**
 * Connects an AI agent to the MCP server. The commands come from the server,
 * from the same source as `mcp:connect`. The server shows a new token one
 * time, and the browser puts it into step 2.
 */
export default function Agents({
    clients,
    firstPrompt,
    tokenPlace,
    expiry,
    agents,
}: AgentsProps) {
    const [client, setClient] = useState(clients[0].id);
    const [token, setToken] = useState<NewToken | null>(null);
    const tokenNote = useRef<HTMLParagraphElement>(null);
    const { run, processing } = useMutation();
    const lastUsedAt =
        agents.find((agent) => agent.id === token?.id)?.last_used_at ?? null;
    const live = useLivePoll({
        only: POLL_ONLY,
        intervalMs: POLL_MS,
        enabled: token !== null && lastUsedAt === null,
    });

    // The new token removes its button, so the text of the token gets the
    // focus.
    useEffect(() => {
        if (token) {
            tokenNote.current?.focus();
        }
    }, [token]);

    function makeToken(): void {
        run('make-token', store(), {
            data: { client },
            preserveState: true,
            onFlash: (flash) => {
                const created = (flash as Record<string, unknown>).api_token as
                    NewToken | undefined;

                if (created) {
                    setToken(created);
                }
            },
        });
    }

    return (
        <SettingsLayout>
            <Head title="AI agents (MCP)" />

            <div className="flex flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1
                        tabIndex={-1}
                        className="text-xl font-semibold outline-none"
                    >
                        AI agents (MCP)
                    </h1>
                    <p className="sm:text-sm">
                        One connection opens all your projects. A new project
                        appears with no change.
                    </p>
                    <p className="text-muted-foreground sm:text-sm">
                        Your agent can list the errors, read a stack trace, and
                        resolve, assign or comment on an issue.
                    </p>
                </div>

                <Section id="connect-heading" title="Which agent do you use?">
                    <Tabs
                        value={client}
                        onValueChange={setClient}
                        className="gap-6"
                    >
                        <TabsList
                            aria-labelledby="connect-heading"
                            className="grid w-full grid-cols-2 gap-1 group-data-[orientation=horizontal]/tabs:h-auto sm:grid-cols-4"
                        >
                            {clients.map(({ id, name }) => (
                                <TabsTrigger
                                    key={id}
                                    value={id}
                                    className="h-8 px-3 pointer-coarse:h-11"
                                >
                                    {name}
                                </TabsTrigger>
                            ))}
                        </TabsList>

                        {clients.map(({ id, name, steps }) => (
                            <TabsContent
                                key={id}
                                value={id}
                                className="min-w-0 rounded-md focus-ring"
                            >
                                <ol className="flex flex-col gap-8">
                                    <StepItem
                                        number={1}
                                        title="Make a token for the agent."
                                    >
                                        {token ? (
                                            <p
                                                ref={tokenNote}
                                                tabIndex={-1}
                                                className="text-body outline-none sm:text-sm"
                                            >
                                                Your new token is in step 2.
                                                Mothtrap shows it only now, so
                                                copy it before you leave this
                                                page.
                                            </p>
                                        ) : (
                                            <>
                                                <p className="text-body sm:text-sm">
                                                    The token can read the
                                                    errors and change the issues
                                                    of all your projects. It
                                                    cannot change a project. It
                                                    works for{' '}
                                                    {expiryLabel(expiry)}.
                                                </p>
                                                <Button
                                                    className="pointer-coarse:h-11"
                                                    onClick={makeToken}
                                                    loading={processing(
                                                        'make-token',
                                                    )}
                                                >
                                                    <KeyRound aria-hidden />
                                                    Make a token for{' '}
                                                    {id === 'json'
                                                        ? 'your agent'
                                                        : name}
                                                </Button>
                                            </>
                                        )}
                                    </StepItem>

                                    {steps.map((step, index) => (
                                        <StepItem
                                            key={step.title}
                                            number={index + 2}
                                            title={step.title}
                                        >
                                            <CodeBlock
                                                className={CODE_CLASS}
                                                code={
                                                    token
                                                        ? step.code.replace(
                                                              tokenPlace,
                                                              token.value,
                                                          )
                                                        : step.code
                                                }
                                                language={step.language}
                                                label={`Code of step ${index + 2}`}
                                                copyLabel={`Copy the code of step ${index + 2}`}
                                            />
                                            {step.note && (
                                                <p className="text-body sm:text-sm">
                                                    <StepText
                                                        text={step.note}
                                                    />
                                                </p>
                                            )}
                                        </StepItem>
                                    ))}

                                    <StepItem
                                        number={steps.length + 2}
                                        title="Ask your agent this:"
                                    >
                                        <CodeBlock
                                            className={CODE_CLASS}
                                            code={firstPrompt}
                                            language="prompt"
                                            label="First prompt"
                                            copyLabel="Copy the first prompt"
                                        />
                                        <ConnectionStatus
                                            token={token}
                                            lastUsedAt={lastUsedAt}
                                            live={live}
                                        />
                                    </StepItem>
                                </ol>
                            </TabsContent>
                        ))}
                    </Tabs>
                    <p className="text-muted-foreground sm:text-sm">
                        The commands are for bash and zsh.
                    </p>
                </Section>

                <Section
                    id="agents-heading"
                    title="Your agents"
                    description={
                        <>
                            To disconnect an agent, revoke its token on{' '}
                            <Link href={tokensIndex()} className={LINK_CLASS}>
                                API tokens
                            </Link>
                            .
                        </>
                    }
                >
                    {agents.length === 0 ? (
                        <p className="text-muted-foreground sm:text-sm">
                            No agent has a token.
                        </p>
                    ) : (
                        <ul className="flex flex-col divide-y rounded-xl bg-card px-5 shadow-sm ring-1 ring-edge">
                            {agents.map((agent) => (
                                <li
                                    key={agent.id}
                                    className="flex flex-wrap justify-between gap-x-4 gap-y-1 py-3 sm:text-sm"
                                >
                                    <span className="font-medium break-all">
                                        {agent.name}
                                    </span>
                                    <span className="text-muted-foreground">
                                        Last used:{' '}
                                        <Time
                                            value={agent.last_used_at}
                                            fallback="Never"
                                        />
                                    </span>
                                </li>
                            ))}
                        </ul>
                    )}
                </Section>

                <Section id="caution-heading" title="Read before you approve">
                    <p className="text-body sm:text-sm">
                        Any person can send an error with the browser key of a
                        project, so read each action of your agent before you
                        approve it.
                    </p>
                </Section>
            </div>
        </SettingsLayout>
    );
}
