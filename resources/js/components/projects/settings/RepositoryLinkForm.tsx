import { Link, router, useForm, usePage } from '@inertiajs/react';
import { ExternalLink } from 'lucide-react';
import { useState } from 'react';

import { Advanced } from '@/components/common/Advanced';
import { Banner } from '@/components/common/Banner';
import { ErrorState } from '@/components/common/ErrorState';
import { Field, FieldShell } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { Time } from '@/components/common/Time';
import { Button } from '@/components/ui/button';
import {
    NativeSelectOptGroup,
    NativeSelectOption,
} from '@/components/ui/native-select';
import { Skeleton } from '@/components/ui/skeleton';
import { Textarea } from '@/components/ui/textarea';
import { index as integrationsIndex } from '@/routes/integrations';
import { destroy, update } from '@/routes/projects/repository';
import type {
    GithubRepositories,
    RepositoryLink,
    RepositorySettings,
    ResolveByCommitState,
} from '@/types/projects';

type RepositoryLinkFormProps = {
    projectId: number;
    /** Undefined while the deferred prop loads. */
    repository: RepositorySettings | undefined;
    /**
     * The repositories of the GitHub installations. Null with no
     * installation, undefined while the deferred prop loads.
     */
    github?: GithubRepositories | null;
    canUpdate: boolean;
};

/** Tells if a deferred prop did not load, and loads only that prop again. */
function useRetry(name: 'repository' | 'github') {
    const { rescuedProps } = usePage();
    const [retrying, setRetrying] = useState(false);

    return {
        failed: rescuedProps?.includes(name) ?? false,
        retrying,
        retry: () => {
            setRetrying(true);
            router.reload({
                only: [name],
                onFinish: () => setRetrying(false),
            });
        },
    };
}

/** The value of a picker option: the installation id and the repository id. */
function pickKey(installationId: number, repositoryId: number): string {
    return `${installationId}:${repositoryId}`;
}

const PREFIX_EXAMPLES = [
    ['Docker image', '/var/www/html/'],
    ['Laravel Forge', '/home/forge/shop.example.com/'],
    ['Envoyer or Deployer', '/home/forge/shop/releases/*/'],
    ['Laravel Vapor', '/var/task/'],
] as const;

/** The present branch, folder and prefixes, for the closed part. */
function repositorySummary(link: RepositoryLink | null): string {
    const prefixes = link?.strip_prefixes?.length ?? 0;
    const parts = [
        `The default branch is ${link?.default_branch ?? 'main'}.`,
        link?.source_root && `The source root is ${link.source_root}.`,
        prefixes === 0
            ? 'Mothtrap finds the path prefixes.'
            : `${prefixes} path ${prefixes === 1 ? 'prefix' : 'prefixes'}.`,
    ];

    return parts.filter(Boolean).join(' ');
}

/** The first error of a list field, for example `strip_prefixes.2`. */
function listError(
    errors: Partial<Record<string, string>>,
    name: string,
): string | undefined {
    return (
        errors[name] ??
        Object.entries(errors).find(([key]) => key.startsWith(`${name}.`))?.[1]
    );
}

function LinkForm({
    projectId,
    link,
    github,
    canUpdate,
}: {
    projectId: number;
    link: RepositoryLink | null;
    github: GithubRepositories | null | undefined;
    canUpdate: boolean;
}) {
    const form = useForm({
        repository: link ? `${link.owner}/${link.name}` : '',
        picked:
            link?.github_installation_id && link.github_repository_id
                ? pickKey(
                      link.github_installation_id,
                      link.github_repository_id,
                  )
                : '',
        default_branch: link?.default_branch ?? 'main',
        source_root: link?.source_root ?? '',
        strip_prefixes: (link?.strip_prefixes ?? []).join('\n'),
    });
    const list = useRetry('github');
    const installations = github?.installations ?? [];
    const choices = installations.flatMap((installation) =>
        installation.repositories.map((repository) => ({
            key: pickKey(installation.id, repository.id),
            repository,
        })),
    );
    const picking = choices.length > 0;
    const pickedIsListed = choices.some(
        (choice) => choice.key === form.data.picked,
    );
    const remove = useForm({});
    const errors: Partial<Record<string, string>> = form.errors;
    const disabled = !canUpdate;

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                form.transform((data) => {
                    const [owner = '', ...rest] = data.repository
                        .trim()
                        .split('/');
                    // With no list (no installation, an error or a load),
                    // the saved repository keeps its GitHub ids while its
                    // name does not change.
                    const keepSaved =
                        !picking &&
                        link !== null &&
                        data.repository.trim() === `${link.owner}/${link.name}`;
                    const sendIds =
                        data.picked !== '' &&
                        (picking ? pickedIsListed : keepSaved);
                    const [installationId, repositoryId] = sendIds
                        ? data.picked.split(':').map(Number)
                        : [null, null];

                    return {
                        owner,
                        name: rest.join('/'),
                        github_installation_id: installationId,
                        github_repository_id: repositoryId,
                        default_branch: data.default_branch,
                        source_root: data.source_root,
                        strip_prefixes: data.strip_prefixes
                            .split('\n')
                            .map((prefix) => prefix.trim())
                            .filter(Boolean),
                    };
                });
                form.submit(update(projectId), { preserveScroll: true });
            }}
        >
            {link?.access_lost && (
                <Banner
                    variant="warning"
                    title="The GitHub installation lost access to this repository."
                >
                    The code links still work. To use the GitHub App for this
                    repository, add it to the installation on GitHub, or pick
                    another repository.
                </Banner>
            )}
            {github === null && canUpdate && (
                <p className="text-sm text-muted-foreground">
                    Mothtrap has no active GitHub installation for this
                    organization, so only the code links work. To pick the
                    repository from a list,{' '}
                    <Link
                        href={integrationsIndex()}
                        className="rounded-sm underline underline-offset-2 focus-ring"
                    >
                        connect GitHub on the Integrations page
                    </Link>
                    .
                </p>
            )}
            {github === undefined && list.failed && canUpdate && (
                <div
                    role="alert"
                    className="flex flex-wrap items-center justify-between gap-3"
                >
                    <p className="text-sm text-muted-foreground">
                        The list of GitHub repositories did not load. Try again,
                        or type the repository.
                    </p>
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        loading={list.retrying}
                        onClick={list.retry}
                    >
                        Try again
                    </Button>
                </div>
            )}
            {picking && (
                <SelectField
                    name="picked"
                    label="Repository on GitHub"
                    value={pickedIsListed ? form.data.picked : ''}
                    onChange={(event) => {
                        const choice = choices.find(
                            (item) => item.key === event.target.value,
                        );

                        form.setData('picked', choice ? choice.key : '');

                        if (choice) {
                            form.setData(
                                'repository',
                                choice.repository.full_name,
                            );
                            form.setData(
                                'default_branch',
                                choice.repository.default_branch,
                            );
                        }
                    }}
                    hint="The repositories that the GitHub App can read. Pick one, or type a repository."
                    error={errors.github_repository_id}
                    disabled={disabled}
                >
                    <NativeSelectOption value="">
                        Type a repository
                    </NativeSelectOption>
                    {installations.map((installation) => (
                        <NativeSelectOptGroup
                            key={installation.id}
                            label={installation.account_login}
                        >
                            {installation.repositories.map((repository) => (
                                <NativeSelectOption
                                    key={repository.id}
                                    value={pickKey(
                                        installation.id,
                                        repository.id,
                                    )}
                                >
                                    {repository.full_name}
                                </NativeSelectOption>
                            ))}
                        </NativeSelectOptGroup>
                    ))}
                </SelectField>
            )}
            {installations
                .filter((installation) => installation.error)
                .map((installation) => (
                    <p
                        key={installation.id}
                        className="text-sm text-muted-foreground"
                    >
                        GitHub did not list the repositories of{' '}
                        {installation.account_login}. {installation.error}
                    </p>
                ))}
            {(!picking || !pickedIsListed) && (
                <Field
                    name="repository"
                    label="GitHub repository"
                    placeholder="acme/shop"
                    autoComplete="off"
                    spellCheck={false}
                    value={form.data.repository}
                    onChange={(event) =>
                        form.setData('repository', event.target.value)
                    }
                    hint="The owner and the name, for example acme/shop."
                    error={
                        errors.owner ??
                        errors.name ??
                        errors.web_url ??
                        errors.github_repository_id
                    }
                    disabled={disabled}
                />
            )}
            <Advanced
                summary={repositorySummary(link)}
                hasError={Boolean(
                    errors.default_branch ??
                    errors.source_root ??
                    listError(errors, 'strip_prefixes'),
                )}
            >
                <div className="flex flex-col gap-6">
                    <div className="grid items-start gap-6 sm:grid-cols-2">
                        <Field
                            name="default_branch"
                            label="Default branch"
                            autoComplete="off"
                            spellCheck={false}
                            value={form.data.default_branch}
                            onChange={(event) =>
                                form.setData(
                                    'default_branch',
                                    event.target.value,
                                )
                            }
                            hint="A link opens this branch when the release has no commit."
                            error={errors.default_branch}
                            disabled={disabled}
                        />
                        <Field
                            name="source_root"
                            label="Source root (optional)"
                            placeholder="apps/shop"
                            autoComplete="off"
                            spellCheck={false}
                            value={form.data.source_root}
                            onChange={(event) =>
                                form.setData('source_root', event.target.value)
                            }
                            hint="The folder of the app in a monorepo."
                            error={errors.source_root}
                            disabled={disabled}
                        />
                    </div>
                    <FieldShell
                        id="strip_prefixes"
                        label="Path prefixes (optional)"
                        hint={
                            <>
                                One prefix on each line, at most 10. Mothtrap
                                removes the first prefix that matches from the
                                full path of a frame. A{' '}
                                <code className="font-mono">*</code> matches one
                                folder.
                            </>
                        }
                        error={listError(errors, 'strip_prefixes')}
                    >
                        {(control) => (
                            <Textarea
                                {...control}
                                name="strip_prefixes"
                                rows={3}
                                spellCheck={false}
                                className="font-mono"
                                placeholder="/var/www/html/"
                                value={form.data.strip_prefixes}
                                onChange={(event) =>
                                    form.setData(
                                        'strip_prefixes',
                                        event.target.value,
                                    )
                                }
                                disabled={disabled}
                            />
                        )}
                    </FieldShell>
                    <table className="text-sm">
                        <caption className="sr-only">Prefix examples</caption>
                        <thead className="text-left text-muted-foreground">
                            <tr>
                                <th
                                    scope="col"
                                    className="pr-4 pb-1 font-medium"
                                >
                                    Host
                                </th>
                                <th scope="col" className="pb-1 font-medium">
                                    Prefix
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {PREFIX_EXAMPLES.map(([host, prefix]) => (
                                <tr key={host}>
                                    <td className="py-0.5 pr-4 text-muted-foreground">
                                        {host}
                                    </td>
                                    <td className="py-0.5 font-mono text-[0.8125rem] break-all">
                                        {prefix}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </Advanced>
            {canUpdate && (
                <div className="flex flex-wrap gap-3">
                    <Button
                        type="submit"
                        variant="secondary"
                        loading={form.processing}
                        disabled={!form.isDirty && link !== null}
                    >
                        Save the repository link
                    </Button>
                    {link && (
                        <Button
                            type="button"
                            variant="outline"
                            loading={remove.processing}
                            onClick={() =>
                                remove.submit(destroy(projectId), {
                                    preserveScroll: true,
                                })
                            }
                        >
                            Remove the link
                        </Button>
                    )}
                </div>
            )}
        </form>
    );
}

function Preview({
    preview,
}: {
    preview: NonNullable<RepositorySettings['preview']>;
}) {
    return (
        <div className="flex flex-col gap-2">
            <h3 className="text-sm font-medium text-foreground">
                Links of the latest event
            </h3>
            <p className="text-sm text-muted-foreground">
                Release{' '}
                <span className="font-mono text-foreground">
                    {preview.release ?? 'none'}
                </span>
                . If an app frame has no link, open Advanced and add a path
                prefix.
            </p>
            {preview.frames.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                    The latest event has no app frames.
                </p>
            ) : (
                <ul className="flex flex-col divide-y divide-edge rounded-lg bg-muted/60">
                    {preview.frames.map((frame, index) => {
                        const url =
                            typeof frame.source_url === 'string' &&
                            frame.source_url.startsWith('https://')
                                ? frame.source_url
                                : null;
                        const location = frame.lineno
                            ? `${frame.path ?? ''}:${frame.lineno}`
                            : (frame.path ?? '');

                        return (
                            <li
                                key={index}
                                className="flex min-w-0 items-center gap-3 px-3 py-2"
                            >
                                <span className="min-w-0 flex-1 font-mono text-xs break-all">
                                    {location}
                                </span>
                                {url ? (
                                    <a
                                        href={url}
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        aria-label={`Open ${location} on GitHub`}
                                        className="inline-flex shrink-0 items-center gap-1 rounded-sm text-xs underline underline-offset-2 focus-ring"
                                    >
                                        {frame.source_ref === 'branch'
                                            ? 'Open the branch'
                                            : 'Open the commit'}
                                        <ExternalLink
                                            aria-hidden
                                            className="size-3.5"
                                        />
                                    </a>
                                ) : (
                                    <span className="shrink-0 text-xs text-muted-foreground">
                                        No link
                                    </span>
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}
        </div>
    );
}

/**
 * The state of the two paths of resolve by commit. The webhook resolves an
 * issue "in the next release". The deploy scan resolves it in the release
 * of the deploy.
 */
function ResolveState({ resolve }: { resolve: ResolveByCommitState }) {
    return (
        <div className="flex flex-col gap-2">
            <h3 className="text-sm font-medium text-foreground">
                Resolve by commit
            </h3>
            <p className="text-sm text-muted-foreground">
                A commit or a merged pull request into the default branch with
                &quot;Fixes&quot; and the short id of an issue resolves the
                issue.
            </p>
            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
                <dt className="text-muted-foreground">Last webhook</dt>
                <dd className="min-w-0">
                    <Time value={resolve.last_webhook_at} fallback="Never" />
                </dd>
                <dt className="text-muted-foreground">
                    Last deploy with a commit
                </dt>
                <dd className="min-w-0">
                    <Time value={resolve.last_deploy_at} fallback="Never" />
                    {resolve.last_deploy_at &&
                        resolve.last_deploy_environment && (
                            <span className="text-muted-foreground">
                                {' '}
                                in {resolve.last_deploy_environment}
                            </span>
                        )}
                </dd>
            </dl>
            {resolve.last_deploy_detail && (
                <p className="text-sm text-muted-foreground">
                    {resolve.last_deploy_detail}
                </p>
            )}
            {!resolve.webhook_active && (
                <p className="text-sm text-muted-foreground">
                    The GitHub App has no webhook delivery yet. If GitHub cannot
                    reach this instance, resolve by commit uses deploys only.
                </p>
            )}
        </div>
    );
}

/**
 * The repository link of a project and a preview of the code links of the
 * latest event. The server builds each link. A link opens only an `https://`
 * URL.
 */
export function RepositoryLinkForm({
    projectId,
    repository,
    github,
    canUpdate,
}: RepositoryLinkFormProps) {
    const link = useRetry('repository');

    if (repository === undefined && link.failed) {
        return (
            <ErrorState
                title="The repository link did not load."
                description="The other settings work. Try again to load this section."
                onRetry={link.retry}
                retrying={link.retrying}
            />
        );
    }

    if (repository === undefined) {
        return (
            <div className="flex flex-col gap-3" aria-busy="true">
                <span className="sr-only">Loading the repository link</span>
                <Skeleton className="h-9 w-full" />
                <Skeleton className="h-9 w-2/3" />
            </div>
        );
    }

    return (
        <div className="flex flex-col gap-8">
            <LinkForm
                // A saved link gives the form new start values.
                key={JSON.stringify(repository.link)}
                projectId={projectId}
                link={repository.link}
                github={github}
                canUpdate={canUpdate}
            />
            {repository.resolve && (
                <ResolveState resolve={repository.resolve} />
            )}
            {repository.preview && <Preview preview={repository.preview} />}
        </div>
    );
}
