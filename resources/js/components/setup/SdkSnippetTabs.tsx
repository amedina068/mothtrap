import { Link } from '@inertiajs/react';
import type { ReactNode, Ref } from 'react';

import { CodeBlock } from '@/components/setup/CodeBlock';
import { SecretField } from '@/components/setup/SecretField';
import { Button } from '@/components/ui/button';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { index as keysIndex } from '@/routes/projects/keys';
import type {
    ProjectConnection,
    SdkGroup,
    SdkSnippet,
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
};

/** Says where the server key is, or gives a way to get one. */
function ServerKeyNote({
    serverKey,
    keyNote,
    canManageKeys,
    makingKey,
    onMakeKey,
}: Pick<
    SdkSnippetsProps,
    'serverKey' | 'keyNote' | 'canManageKeys' | 'makingKey' | 'onMakeKey'
>) {
    if (serverKey) {
        return (
            <p
                ref={keyNote}
                tabIndex={-1}
                className="text-body outline-none sm:text-sm"
            >
                Your new server key is in the code below. Mothtrap shows it only
                now, so copy the code before you leave this page.
            </p>
        );
    }

    if (!canManageKeys) {
        return (
            <p className="text-body sm:text-sm">
                Ask an owner or an admin for the server key, and put it in place
                of <code className="font-mono">{SERVER_KEY}</code>.
            </p>
        );
    }

    return (
        <div className="flex flex-col items-start gap-3">
            <p className="text-body sm:text-sm">
                Mothtrap shows a server key only when it is new. Make a new key
                to put it in the code below. The other keys do not change.
            </p>
            <Button onClick={onMakeKey} loading={makingKey}>
                Make a new server key
            </Button>
        </div>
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

function SnippetSteps({
    snippet,
    children,
}: {
    snippet: SdkSnippet;
    children: ReactNode;
}) {
    return (
        <div className="flex flex-col gap-6">
            {children}
            <ol className="flex flex-col gap-6">
                {snippet.steps.map((step, index) => (
                    <li
                        key={index}
                        className="grid grid-cols-[1.5rem_minmax(0,1fr)] gap-x-3 gap-y-2"
                    >
                        <span
                            aria-hidden
                            className="flex size-6 items-center justify-center rounded-full bg-muted font-mono text-xs text-muted-foreground"
                        >
                            {index + 1}
                        </span>
                        <p className="self-center break-words text-body sm:text-sm">
                            {step.title}
                        </p>
                        <CodeBlock
                            className="col-span-2 sm:col-span-1 sm:col-start-2"
                            code={step.code}
                            language={step.language}
                            label={`Code of step ${index + 1}`}
                            copyLabel={`Copy the code of step ${index + 1}`}
                        />
                    </li>
                ))}
            </ol>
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
    ...keyProps
}: SdkSnippetsProps) {
    const { serverKey } = keyProps;
    const withKey = (code: string) =>
        serverKey ? code.replaceAll(SERVER_KEY, serverKey) : code;
    const uses = (snippet: SdkSnippet, key: string) =>
        snippet.steps.some((step) => step.code.includes(key));
    const snippets = groups.flatMap((group) => group.snippets);
    const tab = platform ? (TABS[platform] ?? platform) : undefined;
    const { url, browser_key: browserKey } = connection.mothtrap;

    return (
        <Tabs defaultValue={tab} className="gap-6">
            {/* Each choice is visible at each width. */}
            <TabsList
                aria-label="What is your app?"
                className="h-auto w-full flex-wrap justify-start gap-1 group-data-[orientation=horizontal]/tabs:h-auto"
            >
                {snippets.map((snippet) => (
                    <TabsTrigger
                        key={snippet.id}
                        value={snippet.id}
                        className="h-8 flex-none px-3"
                    >
                        {snippet.label}
                    </TabsTrigger>
                ))}
                <TabsTrigger value="other" className="h-8 flex-none px-3">
                    Other
                </TabsTrigger>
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
                    >
                        {uses(snippet, SERVER_KEY) && (
                            <ServerKeyNote {...keyProps} />
                        )}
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
                <ServerKeyNote {...keyProps} />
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
                    <CodeBlock
                        code={withKey(testEvent.code)}
                        language={testEvent.language}
                        label="Test command"
                        copyLabel="Copy the test command"
                    />
                </div>
            </TabsContent>
        </Tabs>
    );
}
