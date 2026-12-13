import { CodeBlock } from '@/components/setup/CodeBlock';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import type { SdkGroup, SdkSnippet } from '@/types/sdk-snippets';

function SnippetSteps({ snippet }: { snippet: SdkSnippet }) {
    return (
        <div className="flex flex-col gap-4">
            <p className="text-muted-foreground sm:text-sm">
                Package:{' '}
                <code className="font-mono text-[0.8125rem] text-foreground">
                    {snippet.package}
                </code>
            </p>
            {snippet.note && (
                <p className="rounded-lg bg-warning/10 px-3 py-2 text-foreground sm:text-sm">
                    {snippet.note}
                </p>
            )}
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
                        <p className="self-center text-body sm:text-sm">
                            {step.title}
                        </p>
                        <CodeBlock
                            className="col-start-2"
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
 * The SDK snippets: one tab for each SDK family (Sentry, Rollbar), and in
 * each family one tab for each platform.
 */
export function SdkSnippetTabs({ groups }: { groups: SdkGroup[] }) {
    return (
        <Tabs defaultValue={groups[0]?.id} className="gap-4">
            <TabsList aria-label="SDK family">
                {groups.map((group) => (
                    <TabsTrigger
                        key={group.id}
                        value={group.id}
                        className="px-3"
                    >
                        {group.label}
                    </TabsTrigger>
                ))}
            </TabsList>

            {groups.map((group) => (
                <TabsContent
                    key={group.id}
                    value={group.id}
                    className="flex min-w-0 flex-col gap-4"
                >
                    <p className="text-body sm:text-sm">{group.summary}</p>

                    <Tabs
                        defaultValue={group.snippets[0]?.id}
                        className="gap-4"
                    >
                        {/* Many platforms scroll inside the strip at 360 px. */}
                        <TabsList
                            variant="line"
                            aria-label={`${group.label} platform`}
                            className="h-auto max-w-full justify-start overflow-x-auto pb-2"
                        >
                            {group.snippets.map((snippet) => (
                                <TabsTrigger
                                    key={snippet.id}
                                    value={snippet.id}
                                    className="flex-none px-3"
                                >
                                    {snippet.label}
                                </TabsTrigger>
                            ))}
                        </TabsList>

                        {group.snippets.map((snippet) => (
                            <TabsContent
                                key={snippet.id}
                                value={snippet.id}
                                className="min-w-0 rounded-md focus-ring"
                            >
                                <SnippetSteps snippet={snippet} />
                            </TabsContent>
                        ))}
                    </Tabs>
                </TabsContent>
            ))}
        </Tabs>
    );
}
