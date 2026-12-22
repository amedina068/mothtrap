import { Head } from '@inertiajs/react';
import { ExternalLink } from 'lucide-react';
import { useRef } from 'react';

import { Banner } from '@/components/common/Banner';
import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { EmptyState } from '@/components/common/EmptyState';
import { Time } from '@/components/common/Time';
import { CreateGithubAppForm } from '@/components/integrations/CreateGithubAppForm';
import { LinearSection } from '@/components/integrations/LinearSection';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
import AppLayout from '@/layouts/AppLayout';
import { destroy as destroyApp } from '@/routes/integrations/github/app';
import {
    create as connect,
    destroy as destroyInstallation,
} from '@/routes/integrations/github/installations';
import type {
    GithubAppRow,
    GithubInstallationRow,
    GithubIntegration,
    LinearIntegration,
} from '@/types/integrations';

type IndexProps = {
    github: GithubIntegration;
    linear: LinearIntegration | null;
    can: { create_app: boolean; connect: boolean };
};

function ExternalAnchor({
    href,
    children,
}: {
    href: string;
    children: string;
}) {
    return (
        <a
            href={href}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1 rounded-sm text-sm underline underline-offset-2 focus-ring"
        >
            {children}
            <ExternalLink aria-hidden className="size-3.5" />
        </a>
    );
}

function AppCard({
    app,
    canCreate,
    canConnect,
    onRemove,
}: {
    app: GithubAppRow;
    canCreate: boolean;
    canConnect: boolean;
    onRemove: (app: GithubAppRow) => void;
}) {
    return (
        <div className="flex flex-col gap-4 rounded-xl bg-card p-4 shadow-sm ring-1 ring-edge">
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="flex min-w-0 flex-col gap-1">
                    <h3 className="font-medium wrap-anywhere">{app.slug}</h3>
                    <p className="text-sm text-muted-foreground">
                        {app.host}, owned by {app.owner_login}
                        {app.is_enterprise && ' (GitHub Enterprise Server)'}
                    </p>
                    <p className="text-sm text-muted-foreground">
                        {app.webhook_active ? (
                            <>
                                Last webhook delivery{' '}
                                <Time value={app.last_webhook_at} />
                            </>
                        ) : (
                            'No webhook delivery yet.'
                        )}
                    </p>
                </div>
                <div className="flex flex-wrap items-center gap-3">
                    <ExternalAnchor href={app.html_url}>
                        Open the app on GitHub
                    </ExternalAnchor>
                    {canConnect && app.readable && (
                        <Button asChild size="sm">
                            <a href={connect({ query: { app: app.id } }).url}>
                                Connect GitHub
                            </a>
                        </Button>
                    )}
                    {canCreate && (
                        <Button
                            size="sm"
                            variant="outline"
                            onClick={() => onRemove(app)}
                        >
                            Remove the GitHub App
                        </Button>
                    )}
                </div>
            </div>
            {!app.readable && (
                <Banner
                    variant="destructive"
                    title="Mothtrap cannot read the credentials of this GitHub App."
                >
                    {canCreate
                        ? 'APP_KEY changed or the private key is not valid. Remove the app and create it again.'
                        : 'Ask the instance owner to create the GitHub App again.'}
                </Banner>
            )}
        </div>
    );
}

const STATE_LABELS = {
    suspended: 'Suspended on GitHub',
    removed: 'Removed on GitHub',
} as const;

function InstallationList({
    installations,
    canConnect,
    onRemove,
}: {
    installations: GithubInstallationRow[];
    canConnect: boolean;
    onRemove: (installation: GithubInstallationRow) => void;
}) {
    return (
        <ul className="flex flex-col divide-y divide-edge rounded-xl bg-card shadow-sm ring-1 ring-edge">
            {installations.map((installation) => (
                <li
                    key={installation.id}
                    className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                >
                    <div className="flex min-w-0 flex-col gap-0.5">
                        <span className="font-medium wrap-anywhere">
                            {installation.account_login}
                        </span>
                        <span className="text-sm text-muted-foreground">
                            {installation.repository_selection === 'all'
                                ? 'All repositories'
                                : 'Selected repositories'}
                        </span>
                    </div>
                    <div className="flex flex-wrap items-center gap-3">
                        {installation.state !== 'active' && (
                            <Badge variant="warning" className="inset-ring-0">
                                {STATE_LABELS[installation.state]}
                            </Badge>
                        )}
                        <ExternalAnchor href={installation.settings_url}>
                            Change the repositories on GitHub
                        </ExternalAnchor>
                        {canConnect && (
                            <Button
                                size="sm"
                                variant="outline"
                                onClick={() => onRemove(installation)}
                            >
                                Remove
                            </Button>
                        )}
                    </div>
                </li>
            ))}
        </ul>
    );
}

export default function Index({ github, linear, can }: IndexProps) {
    const heading = useRef<HTMLHeadingElement>(null);
    const appRemoval = useConfirmRemoval((app: GithubAppRow) =>
        destroyApp(app.id),
    );
    const installationRemoval = useConfirmRemoval(
        (installation: GithubInstallationRow) =>
            destroyInstallation(installation.id),
    );
    const readableApp = github.apps.some((app) => app.readable);

    return (
        <AppLayout>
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
                        from commits and create GitHub issues. Connect Linear to
                        create Linear issues.
                    </p>
                </div>

                <section
                    aria-labelledby="github-heading"
                    className="flex flex-col gap-6"
                >
                    <div className="flex flex-col gap-1">
                        <h2
                            id="github-heading"
                            className="text-base font-semibold"
                        >
                            GitHub
                        </h2>
                        <p className="text-muted-foreground sm:text-sm">
                            The instance owner creates one GitHub App. Then an
                            admin of each organization installs it on the
                            repositories of the organization.
                        </p>
                    </div>

                    {!github.reachable && (
                        <Banner
                            variant="warning"
                            title="GitHub cannot reach this instance."
                        >
                            Resolve by commit uses deploys only. To get the
                            webhook, set APP_URL to a public address.
                        </Banner>
                    )}

                    {github.apps.map((app) => (
                        <AppCard
                            key={app.id}
                            app={app}
                            canCreate={can.create_app}
                            canConnect={can.connect}
                            onRemove={appRemoval.ask}
                        />
                    ))}

                    {github.apps.length === 0 &&
                        (can.create_app ? (
                            <CreateGithubAppForm
                                defaultName={github.default_name}
                            />
                        ) : (
                            <EmptyState
                                variant="permission"
                                title="No GitHub App."
                                description="Ask the instance owner to create the GitHub App."
                            />
                        ))}

                    {github.apps.length > 0 &&
                        !readableApp &&
                        can.create_app && (
                            <CreateGithubAppForm
                                defaultName={github.default_name}
                            />
                        )}
                </section>

                {github.apps.length > 0 && (
                    <section
                        aria-labelledby="installations-heading"
                        className="flex flex-col gap-4"
                    >
                        <h2
                            id="installations-heading"
                            className="text-base font-semibold"
                        >
                            Installations of this organization
                        </h2>
                        {github.installations.length > 0 ? (
                            <InstallationList
                                installations={github.installations}
                                canConnect={can.connect}
                                onRemove={installationRemoval.ask}
                            />
                        ) : (
                            <p className="text-sm text-muted-foreground">
                                {can.connect
                                    ? 'No installation yet. Select Connect GitHub, then pick the repositories on GitHub.'
                                    : 'No installation yet. Ask an admin of the organization to connect GitHub.'}
                            </p>
                        )}
                    </section>
                )}

                <LinearSection
                    linear={linear}
                    canConnect={can.connect}
                    fallbackFocus={heading}
                />
            </div>

            <ConfirmDialog
                {...appRemoval.dialog}
                fallbackFocus={heading}
                title={`Remove the GitHub App ${appRemoval.target?.slug ?? ''}?`}
                description="Each organization loses its GitHub installations. The repository links stay, with no GitHub App. Delete the app on GitHub too."
                confirmLabel="Remove the GitHub App"
            />
            <ConfirmDialog
                {...installationRemoval.dialog}
                fallbackFocus={heading}
                title={`Remove the installation of ${installationRemoval.target?.account_login ?? ''}?`}
                description="Mothtrap stops using this installation. The app stays installed on GitHub until you remove it there."
                confirmLabel="Remove the installation"
            />
        </AppLayout>
    );
}
