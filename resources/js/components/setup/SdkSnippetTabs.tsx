import { Link } from '@inertiajs/react';
import { useState, type ReactNode, type Ref } from 'react';

import { CodeBlock } from '@/components/setup/CodeBlock';
import { SecretField } from '@/components/setup/SecretField';
import { StepText } from '@/components/setup/StepText';
import { TestResult, type ErrorState } from '@/components/setup/TestResult';
import { Button } from '@/components/ui/button';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { cn } from '@/lib/utils';
import { index as keysIndex } from '@/routes/projects/keys';
import type {
    ProjectConnection,
    SdkGroup,
    SdkSnippet,
    SdkStep,
    TestEvent,
} from '@/types/sdk-snippets';

/** The text of the server in place of a key that it does not have. */
const SERVER_KEY = 'mts_...';
const BROWSER_KEY = 'mtp_...';

const LINK_CLASS =
    'rounded-sm font-medium text-primary underline underline-offset-4 focus-ring';

/** The tab of the platforms whose tab has another id. */
const TABS: Record<string, string> = { javascript: 'browser' };

type SdkSnippetsProps = {
    projectId: number;
    groups: SdkGroup[];
    testEvent: TestEvent;
    connection: ProjectConnection;
    /** The platform of the project. Null opens no tab. */
    platform: string | null;
    /** The new server key. The page has it one time. */
    serverKey: string | null;
    /** Gets the focus when a new key removes its button. */
    keyNote: Ref<HTMLParagraphElement>;
    canManageKeys: boolean;
    makingKey: boolean;
    onMakeKey: () => void;
    firstError: ErrorState;
};

type KeyProps = Pick<
    SdkSnippetsProps,
    'serverKey' | 'keyNote' | 'canManageKeys' | 'makingKey' | 'onMakeKey'
> & {
    /** False when another button of the page is the primary one. */
    primary: boolean;
};

/** True for a code that does not work, because it has no real key. */
function lacksKey(code: string): boolean {
    return code.includes(SERVER_KEY) || code.includes(BROWSER_KEY);
}

/** Says where the server key of the next code is, or how to get one. */
function ServerKeyNote({
    serverKey,
    keyNote,
    canManageKeys,
    className,
}: KeyProps & { className?: string }) {
    if (serverKey) {
        return (
            <p
                ref={keyNote}
                tabIndex={-1}
                className={cn('text-body outline-none sm:text-sm', className)}
            >
                Your new server key is in the code below. Mothtrap shows it only
                now, so copy the code before you leave this page.
            </p>
        );
    }

    if (!canManageKeys) {
        return (
            <p className={cn('text-body sm:text-sm', className)}>
                Ask an owner or an admin to open this page and click{' '}
                <strong className="font-medium text-foreground">
                    Make a new server key
                </strong>
                . Then put that key in place of{' '}
                <code className="font-mono">{SERVER_KEY}</code>.
            </p>
        );
    }

    return (
        <p className={cn('text-body sm:text-sm', className)}>
            Mothtrap shows a server key only when it is new. Make a new key to
            put it in the code below. The other keys do not change.
        </p>
    );
}

/** The button in the place of the copy button of a code with no real key. */
function MakeKeyButton({
    canManageKeys,
    makingKey,
    onMakeKey,
    primary,
}: KeyProps) {
    return (
        canManageKeys && (
            <Button
                size="sm"
                variant={primary ? 'default' : 'outline'}
                onClick={onMakeKey}
                loading={makingKey}
            >
                Make a new server key
            </Button>
        )
    );
}

function BrowserKeyNote({ projectId }: { projectId: number }) {
    return (
        <p className="text-body sm:text-sm">
            This project has no active browser key. Turn one on on the{' '}
            <Link href={keysIndex(projectId)} className={LINK_CLASS}>
                keys page
            </Link>
            .
        </p>
    );
}

/** The steps from the number `first`. */
function StepList({
    steps,
    first,
    keyProps,
}: {
    steps: SdkStep[];
    first: number;
    keyProps: KeyProps;
}) {
    // One step has the note and the button of the key.
    const keyStep = steps.findIndex((step) =>
        step.code.includes(keyProps.serverKey ?? SERVER_KEY),
    );

    return (
        <ol start={first} className="flex flex-col gap-6">
            {steps.map((step, index) => (
                <li
                    key={index}
                    className="grid grid-cols-[1.5rem_minmax(0,1fr)] gap-x-3 gap-y-2"
                >
                    <span
                        aria-hidden
                        className="flex size-6 items-center justify-center rounded-full bg-muted font-mono text-xs text-muted-foreground"
                    >
                        {first + index}
                    </span>
                    <p className="self-center break-words text-body sm:text-sm">
                        <StepText text={step.title} />
                    </p>
                    {index === keyStep && (
                        <ServerKeyNote
                            {...keyProps}
                            className="col-span-2 sm:col-span-1 sm:col-start-2"
                        />
                    )}
                    <CodeBlock
                        className="col-span-2 sm:col-span-1 sm:col-start-2"
                        code={step.code}
                        language={step.language}
                        label={`Code of step ${first + index}`}
                        copyLabel={
                            lacksKey(step.code)
                                ? undefined
                                : `Copy the code of step ${first + index}`
                        }
                        action={
                            index === keyStep && <MakeKeyButton {...keyProps} />
                        }
                    />
                    {step.other && (
                        <>
                            <p className="col-span-2 break-words text-body sm:col-span-1 sm:col-start-2 sm:text-sm">
                                <StepText text={step.other.title} />
                            </p>
                            <CodeBlock
                                className="col-span-2 sm:col-span-1 sm:col-start-2"
                                code={step.other.code}
                                language={step.language}
                                label={`Other code of step ${first + index}`}
                                copyLabel={
                                    lacksKey(step.other.code)
                                        ? undefined
                                        : `Copy the other code of step ${first + index}`
                                }
                            />
                        </>
                    )}
                </li>
            ))}
        </ol>
    );
}

/** The check of the step that starts the SDK. Laravel has no such step. */
function startCheck(snippet: SdkSnippet): string[] {
    const index = snippet.steps.findIndex((step) => step.starts_sdk);

    return index < 0
        ? []
        : [
              `Your app has the code of step ${index + 1}. This code starts the SDK.`,
          ];
}

function SnippetSteps({
    snippet,
    result,
    keyProps,
    children,
}: {
    snippet: SdkSnippet;
    /** The state of the first error, after the step that sends it. */
    result: ReactNode;
    keyProps: KeyProps;
    children: ReactNode;
}) {
    const necessary = snippet.steps.filter((step) => !step.optional);
    const optional = snippet.steps.filter((step) => step.optional);

    return (
        <div className="flex flex-col gap-6">
            {children}
            <StepList steps={necessary} first={1} keyProps={keyProps} />
            {result}
            {optional.length > 0 && (
                <>
                    <h3 className="text-sm font-medium text-foreground">
                        Optional
                    </h3>
                    <StepList
                        steps={optional}
                        first={necessary.length + 1}
                        keyProps={keyProps}
                    />
                </>
            )}
        </div>
    );
}

/**
 * The question "What is your app?" of the setup guide, and the steps for the
 * answer. The steps have the real values of the project. The server never
 * has the server key, so the browser puts a new key into the steps.
 */
export function SdkSnippets({
    projectId,
    groups,
    testEvent,
    connection,
    platform,
    firstError,
    ...keys
}: SdkSnippetsProps) {
    const { serverKey } = keys;
    // After the first error, "Open the issue" is the primary button.
    const keyProps = { ...keys, primary: firstError.status !== 'received' };
    const withKey = (code: string) =>
        serverKey ? code.replaceAll(SERVER_KEY, serverKey) : code;
    const uses = (snippet: SdkSnippet, key: string) =>
        snippet.steps.some((step) => step.code.includes(key));
    const snippets = groups.flatMap((group) => group.snippets);
    const [tab, setTab] = useState(
        platform ? (TABS[platform] ?? platform) : '',
    );
    const { url, browser_key: browserKey } = connection.mothtrap;

    // With no choice, the tabs look like the choices of a new project.
    const chosen = tab !== '';
    const reach = `\`${url}\` opens from the computer of the app.`;
    const cause = (place: string) =>
        `If the ${place} has a line with \`[mothtrap]\`, the line tells the cause.`;

    return (
        <Tabs
            value={tab}
            onValueChange={setTab}
            // The focus of the keyboard does not choose an app.
            activationMode={chosen ? 'automatic' : 'manual'}
            className="gap-6"
        >
            {!chosen && serverKey && (
                <p className="text-body sm:text-sm">
                    Your new server key is ready. Choose your app to see it in
                    the steps. Mothtrap shows it only now.
                </p>
            )}
            {/* Each choice is visible at each width. */}
            <TabsList
                aria-label="What is your app?"
                className={cn(
                    'h-auto w-full group-data-[orientation=horizontal]/tabs:h-auto',
                    chosen
                        ? 'flex-wrap justify-start gap-1'
                        : 'grid grid-cols-2 gap-2 bg-transparent p-0 sm:grid-cols-4',
                )}
            >
                {[...snippets, { id: 'other', label: 'Other' }].map(
                    ({ id, label }) => (
                        <TabsTrigger
                            key={id}
                            value={id}
                            className={
                                chosen
                                    ? 'h-8 flex-none px-3'
                                    : 'h-auto min-h-10 bg-card px-3 py-2 whitespace-normal text-body shadow-xs inset-ring inset-ring-input hover:bg-accent dark:bg-foreground/5'
                            }
                        >
                            {label}
                        </TabsTrigger>
                    ),
                )}
            </TabsList>

            {snippets.map((snippet) => (
                <TabsContent
                    key={snippet.id}
                    value={snippet.id}
                    className="min-w-0 rounded-md focus-ring"
                >
                    <SnippetSteps
                        snippet={{
                            ...snippet,
                            steps: snippet.steps.map((step) => ({
                                ...step,
                                code: withKey(step.code),
                            })),
                        }}
                        keyProps={keyProps}
                        result={
                            <TestResult
                                state={firstError}
                                checks={
                                    uses(snippet, SERVER_KEY)
                                        ? [
                                              ...(serverKey
                                                  ? []
                                                  : [
                                                        `\`MOTHTRAP_KEY\` has your key, not \`${SERVER_KEY}\`.`,
                                                    ]),
                                              'The file `.env` is in the folder where you run the commands.',
                                              ...startCheck(snippet),
                                              cause('output or the log'),
                                              reach,
                                          ]
                                        : [
                                              ...(uses(snippet, BROWSER_KEY)
                                                  ? [
                                                        `The code has your key, not \`${BROWSER_KEY}\`.`,
                                                    ]
                                                  : []),
                                              'You opened the app again after you added the code.',
                                              cause('console of the browser'),
                                              reach,
                                          ]
                                }
                            />
                        }
                    >
                        {uses(snippet, BROWSER_KEY) && (
                            <BrowserKeyNote projectId={projectId} />
                        )}
                    </SnippetSteps>
                </TabsContent>
            ))}

            <TabsContent
                value="other"
                className="flex min-w-0 flex-col gap-6 rounded-md focus-ring"
            >
                <SecretField
                    label="Mothtrap URL"
                    hint="MOTHTRAP_URL"
                    value={url}
                />
                {serverKey && (
                    <SecretField
                        label="Mothtrap server key"
                        hint="MOTHTRAP_KEY, for a back end"
                        value={serverKey}
                    />
                )}
                <SecretField
                    label="Mothtrap browser key"
                    hint="For a front end"
                    value={browserKey}
                    missing={<BrowserKeyNote projectId={projectId} />}
                />
                <div className="flex flex-col gap-2">
                    <h3 className="text-sm font-medium text-foreground">
                        {testEvent.title}
                    </h3>
                    <p className="text-muted-foreground sm:text-sm">
                        {testEvent.description}
                    </p>
                    <ServerKeyNote {...keyProps} />
                    <CodeBlock
                        code={withKey(testEvent.code)}
                        language={testEvent.language}
                        label="Test command"
                        copyLabel={
                            serverKey ? 'Copy the test command' : undefined
                        }
                        action={<MakeKeyButton {...keyProps} />}
                    />
                    <TestResult
                        state={firstError}
                        checks={[
                            ...(serverKey
                                ? []
                                : [
                                      `The command has your key, not \`${SERVER_KEY}\`.`,
                                  ]),
                            'The answer has `"accepted":1`.',
                            reach,
                        ]}
                    />
                </div>
            </TabsContent>
        </Tabs>
    );
}
