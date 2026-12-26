import { Head, Link, router } from '@inertiajs/react';
import { CircleCheck, KeyRound } from 'lucide-react';
import {
    useCallback,
    useEffect,
    useLayoutEffect,
    useRef,
    useState,
    type ReactNode,
} from 'react';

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

type Client = {
    id: string;
    name: string;
    steps: Step[];
    /** What to do when the agent does not connect. */
    help: string;
};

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
/** After this time, the page also shows what to do. */
const HELP_MS = 60_000;
/** After this time, the page does a last check and stops. */
const STOP_MS = 5 * 60_000;

/**
 * - `waiting`: the token is new, and the page checks for its first use.
 * - `late`: as `waiting`, but the page also shows what to do.
 * - `checking`: the page does its last check.
 * - `stopped`: the last check found no use. The page checks again when the
 *   person asks or comes back to the tab.
 * - `failed`: as `stopped`, but the last check got no answer.
 */
type Wait = 'waiting' | 'late' | 'checking' | 'stopped' | 'failed';

const ENDED: Wait[] = ['stopped', 'failed'];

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

/** The button leaves the page after a click or a check. */
function CheckAgainButton({
    onClick,
    onFocusLost,
}: {
    onClick: () => void;
    /** The button had the focus when it left the page. */
    onFocusLost: () => void;
}) {
    const button = useRef<HTMLButtonElement>(null);
    const focusLost = useRef(onFocusLost);

    // React runs this cleanup before it removes the button.
    useLayoutEffect(() => {
        const element = button.current;
        const report = focusLost.current;

        return () => {
            if (element && document.activeElement === element) {
                report();
            }
        };
    }, []);

    return (
        <Button
            ref={button}
            variant="outline"
            size="sm"
            className="pointer-coarse:h-11"
            onClick={onClick}
        >
            Check again
        </Button>
    );
}

/**
 * Says whether the agent used the new token. The element stays in place, so
 * a screen reader announces the change.
 */
function ConnectionStatus({
    client,
    token,
    lastUsedAt,
    wait,
    live,
    onCheckAgain,
}: {
    client: Client;
    token: NewToken | null;
    lastUsedAt: string | null;
    wait: Wait;
    live: LivePoll;
    onCheckAgain: () => void;
}) {
    const status = useRef<HTMLDivElement>(null);
    const waits = token !== null && lastUsedAt === null;
    const failed =
        wait === 'failed' ||
        (live.status === 'error' && (wait === 'waiting' || wait === 'late'));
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
    } else if (token && failed) {
        content = (
            <p>The last check failed, so this page stopped its checks.</p>
        );
    } else if (token && wait === 'stopped') {
        content = (
            <p>
                The agent did not use its token, so this page stopped its
                checks.
            </p>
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
            <div
                ref={status}
                role="status"
                tabIndex={-1}
                className="flex flex-col gap-3 text-body outline-none sm:text-sm"
            >
                {content}
                {waits && wait !== 'waiting' && (
                    <p>
                        <StepText text={client.help} />
                    </p>
                )}
            </div>
            {waits && (failed || wait === 'stopped') && (
                <CheckAgainButton
                    onClick={onCheckAgain}
                    onFocusLost={() => status.current?.focus()}
                />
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
    // Each agent has its own token, so a person can disconnect only one.
    const [tokens, setTokens] = useState<Record<string, NewToken>>({});
    const [waits, setWaits] = useState<Record<string, Wait>>({});
    const [newest, setNewest] = useState<number | null>(null);
    const timers = useRef<Record<string, number[]>>({});
    const tokenNote = useRef<HTMLParagraphElement>(null);
    const { run, processing } = useMutation();
    const token = tokens[client] ?? null;
    const wait = waits[client] ?? 'waiting';
    const lastUsedAt =
        agents.find((agent) => agent.id === token?.id)?.last_used_at ?? null;
    const live = useLivePoll({
        only: POLL_ONLY,
        intervalMs: POLL_MS,
        enabled:
            token !== null &&
            lastUsedAt === null &&
            (wait === 'waiting' || wait === 'late'),
    });
    const latest = useRef({ agents, tokens, waits });

    useEffect(() => {
        latest.current = { agents, tokens, waits };
    }, [agents, tokens, waits]);

    // The new token removes its button, so the text of the token gets the
    // focus. A change of the tab moves no focus.
    useEffect(() => {
        if (newest !== null) {
            tokenNote.current?.focus();
        }
    }, [newest]);

    useEffect(() => {
        const started = timers.current;

        return () => Object.values(started).flat().forEach(clearTimeout);
    }, []);

    /**
     * Asks the server one time about the agents of `ids` that did not use
     * their token. One request serves all of them, also in a hidden tab.
     */
    const lastCheck = useCallback((ids: string[]): void => {
        const { agents: known, tokens: made } = latest.current;
        const waiting = ids.filter(
            (id) =>
                !known.find((agent) => agent.id === made[id]?.id)?.last_used_at,
        );
        const change = (next: Wait) =>
            setWaits((current) => ({
                ...current,
                ...Object.fromEntries(waiting.map((id) => [id, next])),
            }));
        const fail = (): false => {
            change('failed');

            return false;
        };

        if (waiting.length === 0) {
            return;
        }

        change('checking');
        router.reload({
            only: POLL_ONLY,
            preserveUrl: true,
            preserveErrors: true,
            showProgress: false,
            onSuccess: () => change('stopped'),
            onHttpException: fail,
            onNetworkError: fail,
        });
    }, []);

    // The person connects the agent in a terminal and then comes back.
    useEffect(() => {
        const check = (): void => {
            if (!document.hidden) {
                const { waits: states } = latest.current;

                lastCheck(
                    Object.keys(states).filter((id) =>
                        ENDED.includes(states[id]),
                    ),
                );
            }
        };

        document.addEventListener('visibilitychange', check);

        return () => document.removeEventListener('visibilitychange', check);
    }, [lastCheck]);

    /** Starts the checks for one agent, from a first or a later state. */
    function startWait(id: string, from: Wait): void {
        const change = (next: Wait) =>
            setWaits((current) => ({ ...current, [id]: next }));

        timers.current[id]?.forEach(clearTimeout);
        timers.current[id] = [
            window.setTimeout(() => lastCheck([id]), STOP_MS),
        ];

        if (from === 'waiting') {
            timers.current[id].push(
                window.setTimeout(() => change('late'), HELP_MS),
            );
        }

        change(from);
    }

    function checkAgain(): void {
        startWait(client, 'late');
        live.resume();
    }

    function makeToken(): void {
        const id = client;

        run('make-token', store(), {
            data: { client: id },
            preserveState: true,
            onFlash: (flash) => {
                const created = (flash as Record<string, unknown>).api_token as
                    NewToken | undefined;

                if (created) {
                    setTokens((current) => ({ ...current, [id]: created }));
                    setNewest(created.id);
                    startWait(id, 'waiting');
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

                        {clients.map((item) => (
                            <TabsContent
                                key={item.id}
                                value={item.id}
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
                                                    cannot delete an issue or
                                                    change a project. It works
                                                    for {expiryLabel(expiry)}.
                                                    Each agent has its own
                                                    token, so you can disconnect
                                                    one agent and keep the
                                                    others.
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
                                                    {item.id === 'json'
                                                        ? 'your agent'
                                                        : item.name}
                                                </Button>
                                            </>
                                        )}
                                    </StepItem>

                                    {item.steps.map((step, index) => (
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
                                                copyLabel={
                                                    token ||
                                                    !step.code.includes(
                                                        tokenPlace,
                                                    )
                                                        ? `Copy the code of step ${index + 2}`
                                                        : undefined
                                                }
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
                                        number={item.steps.length + 2}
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
                                            client={item}
                                            token={token}
                                            lastUsedAt={lastUsedAt}
                                            wait={wait}
                                            live={live}
                                            onCheckAgain={checkAgain}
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
