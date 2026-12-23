import { Link, usePage } from '@inertiajs/react';
import { ExternalLink } from 'lucide-react';
import type { ReactNode, RefObject } from 'react';

import { Banner } from '@/components/common/Banner';
import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { Time } from '@/components/common/Time';
import { CreateGithubAppForm } from '@/components/integrations/CreateGithubAppForm';
import { ReturnAddressBanner } from '@/components/integrations/ReturnAddressBanner';
import { SetupStep, type StepState } from '@/components/integrations/SetupStep';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
import { destroy as destroyApp } from '@/routes/integrations/github/app';
import {
    create as connect,
    destroy as destroyInstallation,
} from '@/routes/integrations/github/installations';
import { create as createProject } from '@/routes/projects';
import { edit as projectSettings } from '@/routes/projects/settings';
import type {
    GithubAppRow,
    GithubInstallationRow,
    GithubIntegration,
    GithubNotice,
} from '@/types/integrations';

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

function StepText({ children }: { children: ReactNode }) {
    return <p className="text-muted-foreground sm:text-sm">{children}</p>;
}

function AppCard({
    app,
    canCreate,
    onRemove,
}: {
    app: GithubAppRow;
    canCreate: boolean;
    onRemove: (app: GithubAppRow) => void;
}) {
    return (
        <div className="flex flex-col gap-4 rounded-xl bg-card p-4 shadow-sm ring-1 ring-edge">
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="flex min-w-0 flex-col gap-1">
                    <h4 className="font-medium wrap-anywhere">{app.slug}</h4>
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
        <ul
            aria-label="Installations of this organization"
            className="flex flex-col divide-y divide-edge rounded-xl bg-card shadow-sm ring-1 ring-edge"
        >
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

/** Step 1: the GitHub App of the instance. Only the instance owner makes it. */
function CreateStep({
    github,
    state,
    canCreate,
    onRemove,
}: {
    github: GithubIntegration;
    state: StepState;
    canCreate: boolean;
    onRemove: (app: GithubAppRow) => void;
}) {
    return (
        <SetupStep number={1} title="Create the GitHub App" state={state}>
            {github.apps.map((app) => (
                <AppCard
                    key={app.id}
                    app={app}
                    canCreate={canCreate}
                    onRemove={onRemove}
                />
            ))}
            {state !== 'done' &&
                (canCreate ? (
                    <>
                        <StepText>
                            Each Mothtrap instance has its own GitHub App. Type
                            who owns the repositories. Mothtrap then shows the
                            app and its permissions, and GitHub asks you to
                            confirm.
                        </StepText>
                        <CreateGithubAppForm
                            defaultName={github.default_name}
                        />
                    </>
                ) : (
                    <StepText>
                        Ask the instance owner to create the GitHub App.
                    </StepText>
                ))}
        </SetupStep>
    );
}

/** What to do in step 2 when no installation is active. */
function InstallHelp({
    installed,
    suspended,
    canConnect,
}: {
    /** Whether the list shows an installation. */
    installed: boolean;
    suspended: boolean;
    canConnect: boolean;
}) {
    if (!canConnect) {
        return (
            <StepText>
                {installed
                    ? 'No installation is active. Ask an admin of the organization to connect GitHub again.'
                    : 'No installation yet. Ask an admin of the organization to connect GitHub.'}
            </StepText>
        );
    }

    if (suspended) {
        return (
            <StepText>
                GitHub suspended the installation. Open it on GitHub with the
                link in the list, then unsuspend it.
            </StepText>
        );
    }

    if (installed) {
        return (
            <StepText>
                The app was removed from GitHub. Select Connect GitHub to
                install it again. Then pick the repository of each project
                again.
            </StepText>
        );
    }

    return (
        <>
            <StepText>
                The app exists, but it cannot read a repository yet. On GitHub,
                select the account and the repositories, then select Install. If
                GitHub asks you to authorize the app, accept. GitHub then sends
                you back to this page.
            </StepText>
            {/* The same text as IF_INSTALLED in github_installations.rs. */}
            <StepText>
                If GitHub shows no Install button, the app is already installed
                on that account. If no other Mothtrap organization uses it, open
                its settings on GitHub, select Uninstall, then select Connect
                GitHub again.
            </StepText>
        </>
    );
}

/** Step 2: an admin installs the app on the GitHub account with the code. */
function InstallStep({
    github,
    state,
    canConnect,
    onRemove,
}: {
    github: GithubIntegration;
    state: StepState;
    canConnect: boolean;
    onRemove: (installation: GithubInstallationRow) => void;
}) {
    const readable = github.apps.filter((app) => app.readable);
    const suspended = github.installations.some(
        (installation) => installation.state === 'suspended',
    );

    return (
        <SetupStep
            number={2}
            title="Install the app on your repositories"
            state={state}
        >
            {github.installations.length > 0 && (
                <InstallationList
                    installations={github.installations}
                    canConnect={canConnect}
                    onRemove={onRemove}
                />
            )}
            {state === 'later' && (
                <StepText>
                    An admin of this organization does this step after the app
                    exists.
                </StepText>
            )}
            {state === 'next' && (
                <InstallHelp
                    installed={github.installations.length > 0}
                    suspended={suspended}
                    canConnect={canConnect}
                />
            )}
            {canConnect && readable.length > 0 && (
                <div className="flex flex-wrap gap-3">
                    {readable.map((app) => (
                        <Button
                            key={app.id}
                            asChild
                            variant={
                                state === 'next' && !suspended
                                    ? 'default'
                                    : 'outline'
                            }
                        >
                            <a href={connect({ query: { app: app.id } }).url}>
                                {state === 'next'
                                    ? 'Connect GitHub'
                                    : 'Connect another GitHub account'}
                                {readable.length > 1 && ` on ${app.host}`}
                            </a>
                        </Button>
                    ))}
                </div>
            )}
        </SetupStep>
    );
}

/** Step 3: an admin picks the repository of each project. */
function RepositoryStep({
    projects,
    state,
    canConnect,
}: {
    projects: GithubIntegration['projects'];
    state: StepState;
    canConnect: boolean;
}) {
    const { linked, total, next } = projects;

    if (state !== 'later' && total === 0) {
        return (
            <SetupStep
                number={3}
                title="Pick the repository of each project"
                state={state}
            >
                <StepText>
                    This organization has no project yet.{' '}
                    {canConnect
                        ? 'Create a project, then pick its repository.'
                        : 'Ask an admin of the organization to create one.'}
                </StepText>
                {canConnect && (
                    <div>
                        <Button asChild>
                            <Link href={createProject()}>Create a project</Link>
                        </Button>
                    </div>
                )}
            </SetupStep>
        );
    }

    return (
        <SetupStep
            number={3}
            title="Pick the repository of each project"
            state={state}
        >
            <StepText>
                {state === 'later'
                    ? 'You do this step in the settings of each project.'
                    : `${linked} of ${total} ${total === 1 ? 'project has' : 'projects have'} a repository from the GitHub App.`}
                {state === 'done' &&
                    ' Suspect commits, GitHub tickets and resolve by commit work for these projects.'}
                {state !== 'later' &&
                    !canConnect &&
                    next &&
                    ' Ask an admin of the organization to pick the others.'}
            </StepText>
            {state !== 'later' && canConnect && next && (
                <div>
                    <Button
                        asChild
                        variant={state === 'next' ? 'default' : 'outline'}
                        className="h-auto min-h-10 max-w-full py-2 whitespace-normal"
                    >
                        <Link
                            href={`${projectSettings(next.id).url}#repository-heading`}
                        >
                            <span className="min-w-0 wrap-anywhere">
                                Pick the repository of {next.name}
                            </span>
                        </Link>
                    </Button>
                </div>
            )}
        </SetupStep>
    );
}

/** The state of the 3 steps. The first step that is not done is the next one. */
function stepStates(github: GithubIntegration): StepState[] {
    const done = [
        github.apps.some((app) => app.readable),
        github.installations.some(
            (installation) => installation.state === 'active',
        ),
        github.projects.linked > 0,
    ];
    const next = done.indexOf(false);

    return done.map((isDone, index) => {
        if (isDone) {
            return 'done';
        }

        return index === next ? 'next' : 'later';
    });
}

/**
 * The GitHub connection as 3 steps: create the app, install it, pick the
 * repositories. The page shows which steps are done, which step is next and
 * who can do it. A problem that GitHub or the server reports at the return
 * shows above the steps, with what to do.
 */
export function GithubSection({
    github,
    canCreate,
    canConnect,
    fallbackFocus,
}: {
    github: GithubIntegration;
    canCreate: boolean;
    canConnect: boolean;
    /** The element that gets the focus after a removal dialog closes. */
    fallbackFocus: RefObject<HTMLElement | null>;
}) {
    const { flash } = usePage();
    const notice = (flash as Record<string, unknown> | undefined)
        ?.github_notice as GithubNotice | undefined;
    const appRemoval = useConfirmRemoval((app: GithubAppRow) =>
        destroyApp(app.id),
    );
    const installationRemoval = useConfirmRemoval(
        (installation: GithubInstallationRow) =>
            destroyInstallation(installation.id),
    );
    const [create, install, repository] = stepStates(github);

    return (
        <section
            aria-labelledby="github-heading"
            className="flex flex-col gap-6"
        >
            <div className="flex flex-col gap-1">
                <h2 id="github-heading" className="text-base font-semibold">
                    GitHub
                </h2>
                <p className="text-muted-foreground sm:text-sm">
                    The setup has 3 steps. The instance owner creates one GitHub
                    App. Then an admin of each organization installs it and
                    picks the repositories.
                </p>
            </div>

            {notice && (
                <Banner variant={notice.variant} title={notice.title}>
                    {notice.detail}
                </Banner>
            )}
            {(canCreate || canConnect) && (
                <ReturnAddressBanner returnUrl={github.return_url} />
            )}
            {!github.reachable && (
                <Banner
                    variant="warning"
                    role="status"
                    title="GitHub cannot reach this instance."
                >
                    {create === 'done'
                        ? 'GitHub cannot send the webhook, so resolve by commit uses deploys only. To get the webhook, set APP_URL to a public https address and restart Mothtrap. Then open the settings of the app on GitHub. Set the callback URL to APP_URL/integrations/github/setup and the webhook URL to APP_URL/api/integrations/github/webhook. Select Active.'
                        : 'You can finish the setup, but GitHub cannot send the webhook. Resolve by commit uses deploys only. To get the webhook, set APP_URL to a public https address and restart Mothtrap before you create the app.'}
                </Banner>
            )}

            <ol className="flex flex-col gap-8">
                <CreateStep
                    github={github}
                    state={create}
                    canCreate={canCreate}
                    onRemove={appRemoval.ask}
                />
                <InstallStep
                    github={github}
                    state={install}
                    canConnect={canConnect}
                    onRemove={installationRemoval.ask}
                />
                <RepositoryStep
                    projects={github.projects}
                    state={repository}
                    canConnect={canConnect}
                />
            </ol>

            <ConfirmDialog
                {...appRemoval.dialog}
                fallbackFocus={fallbackFocus}
                title={`Remove the GitHub App ${appRemoval.target?.slug ?? ''}?`}
                description="Each organization loses its GitHub installations. The repository links stay, with no GitHub App. Delete the app on GitHub too."
                confirmLabel="Remove the GitHub App"
            />
            <ConfirmDialog
                {...installationRemoval.dialog}
                fallbackFocus={fallbackFocus}
                title={`Remove the installation of ${installationRemoval.target?.account_login ?? ''}?`}
                description="Mothtrap stops using this installation. The app stays installed on GitHub until you remove it there."
                confirmLabel="Remove the installation"
            />
        </section>
    );
}
