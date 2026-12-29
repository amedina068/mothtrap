import { Head, Link } from '@inertiajs/react';
import { useRef } from 'react';

import { GithubSection } from '@/components/integrations/GithubSection';
import { JiraSection } from '@/components/integrations/JiraSection';
import { LinearSection } from '@/components/integrations/LinearSection';
import { ShortcutSection } from '@/components/integrations/ShortcutSection';
import AppLayout from '@/layouts/AppLayout';
import { index as agentsIndex } from '@/routes/agents';
import { index as integrationsIndex } from '@/routes/integrations';
import type {
    GithubIntegration,
    JiraIntegration,
    LinearIntegration,
    ShortcutIntegration,
} from '@/types/integrations';

type IndexProps = {
    github: GithubIntegration;
    linear: LinearIntegration | null;
    shortcut: ShortcutIntegration | null;
    jira: JiraIntegration | null;
    can: { create_app: boolean; connect: boolean };
};

export default function Index({
    github,
    linear,
    shortcut,
    jira,
    can,
}: IndexProps) {
    const heading = useRef<HTMLHeadingElement>(null);

    return (
        <AppLayout
            breadcrumbs={[{ title: 'Integrations', href: integrationsIndex() }]}
        >
            <Head title="Integrations" />

            <div className="flex max-w-3xl flex-col gap-10">
                <div className="flex flex-col gap-1">
                    <h1
                        ref={heading}
                        tabIndex={-1}
                        className="text-xl font-semibold outline-none"
                    >
                        Integrations
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Connect GitHub to find suspect commits, resolve issues
                        from commits and create GitHub issues. Connect Linear,
                        Shortcut or Jira to create tickets there.
                    </p>
                    <p className="text-muted-foreground sm:text-sm">
                        To connect Claude Code, Codex or Cursor, open{' '}
                        <Link
                            href={agentsIndex()}
                            className="rounded-sm font-medium text-primary underline underline-offset-4 focus-ring"
                        >
                            AI agents (MCP)
                        </Link>{' '}
                        in your account.
                    </p>
                </div>

                <GithubSection
                    github={github}
                    canCreate={can.create_app}
                    canConnect={can.connect}
                    fallbackFocus={heading}
                />

                <LinearSection
                    linear={linear}
                    canConnect={can.connect}
                    fallbackFocus={heading}
                />

                <ShortcutSection
                    shortcut={shortcut}
                    canConnect={can.connect}
                    fallbackFocus={heading}
                />

                <JiraSection
                    jira={jira}
                    canConnect={can.connect}
                    fallbackFocus={heading}
                />
            </div>
        </AppLayout>
    );
}
