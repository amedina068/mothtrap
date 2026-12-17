import { ChevronDown } from 'lucide-react';
import { useState } from 'react';

import { CodeBlock } from '@/components/setup/CodeBlock';
import { Button } from '@/components/ui/button';
import {
    Collapsible,
    CollapsibleContent,
    CollapsibleTrigger,
} from '@/components/ui/collapsible';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { cn } from '@/lib/utils';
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

/** The summary and the platform tabs of one group of snippets. */
function GroupSnippets({ group }: { group: SdkGroup }) {
    return (
        <div className="flex min-w-0 flex-col gap-4">
            <p className="text-body sm:text-sm">{group.summary}</p>

            <Tabs defaultValue={group.snippets[0]?.id} className="gap-4">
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
        </div>
    );
}

/**
 * One tab for each SDK family (Sentry, Rollbar), and in each family one
 * tab for each platform.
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
                    className="min-w-0"
                >
                    <GroupSnippets group={group} />
                </TabsContent>
            ))}
        </Tabs>
    );
}

/**
 * A group with child groups (the legacy SDKs), closed at first. The
 * trigger opens the summary and the family tabs of the child groups.
 */
function LegacyGroup({ group }: { group: SdkGroup }) {
    const [open, setOpen] = useState(false);
    // "Legacy SDKs" becomes "legacy SDKs" inside the button label.
    const name = group.label.charAt(0).toLowerCase() + group.label.slice(1);

    return (
        <Collapsible
            open={open}
            onOpenChange={setOpen}
            className="flex min-w-0 flex-col gap-4 rounded-lg border border-input p-4"
        >
            <CollapsibleTrigger asChild>
                <Button variant="ghost" className="justify-between">
                    {open ? `Hide the ${name}` : `Show the ${name}`}
                    <ChevronDown
                        aria-hidden
                        className={cn(
                            'transition-transform motion-reduce:transition-none',
                            open && 'rotate-180',
                        )}
                    />
                </Button>
            </CollapsibleTrigger>
            <CollapsibleContent className="flex min-w-0 flex-col gap-4">
                <p className="text-body sm:text-sm">{group.summary}</p>
                <SdkSnippetTabs groups={group.groups} />
            </CollapsibleContent>
        </Collapsible>
    );
}

/**
 * The SDK snippets of the first-run page. A group with snippets (the
 * rustybar SDKs) shows its platform tabs. A group with child groups (the
 * legacy SDKs) is closed at first.
 */
export function SdkSnippets({ groups }: { groups: SdkGroup[] }) {
    return (
        <div className="flex min-w-0 flex-col gap-6">
            {groups.map((group) =>
                group.groups.length > 0 ? (
                    <LegacyGroup key={group.id} group={group} />
                ) : (
                    <GroupSnippets key={group.id} group={group} />
                ),
            )}
        </div>
    );
}
