import { useForm } from '@inertiajs/react';
import { ExternalLink } from 'lucide-react';

import { Field, FieldShell } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { Textarea } from '@/components/ui/textarea';
import { destroy, update } from '@/routes/projects/repository';
import type { RepositoryLink, RepositorySettings } from '@/types/projects';

type RepositoryLinkFormProps = {
    projectId: number;
    /** Undefined while the deferred prop loads. */
    repository: RepositorySettings | undefined;
    canUpdate: boolean;
};

const PREFIX_EXAMPLES = [
    ['Docker image', '/var/www/html/'],
    ['Laravel Forge', '/home/forge/shop.example.com/'],
    ['Envoyer or Deployer', '/home/forge/shop/releases/*/'],
    ['Laravel Vapor', '/var/task/'],
] as const;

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
    canUpdate,
}: {
    projectId: number;
    link: RepositoryLink | null;
    canUpdate: boolean;
}) {
    const form = useForm({
        repository: link ? `${link.owner}/${link.name}` : '',
        default_branch: link?.default_branch ?? 'main',
        source_root: link?.source_root ?? '',
        strip_prefixes: (link?.strip_prefixes ?? []).join('\n'),
    });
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

                    return {
                        owner,
                        name: rest.join('/'),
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
                error={errors.owner ?? errors.name ?? errors.web_url}
                disabled={disabled}
            />
            <div className="grid items-start gap-6 sm:grid-cols-2">
                <Field
                    name="default_branch"
                    label="Default branch"
                    autoComplete="off"
                    spellCheck={false}
                    value={form.data.default_branch}
                    onChange={(event) =>
                        form.setData('default_branch', event.target.value)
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
                        One prefix on each line, at most 10. Mothtrap removes
                        the first prefix that matches from the full path of a
                        frame. A <code className="font-mono">*</code> matches
                        one folder.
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
                            form.setData('strip_prefixes', event.target.value)
                        }
                        disabled={disabled}
                    />
                )}
            </FieldShell>
            <table className="text-sm">
                <caption className="sr-only">Prefix examples</caption>
                <thead className="text-left text-muted-foreground">
                    <tr>
                        <th scope="col" className="pr-4 pb-1 font-medium">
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
            {canUpdate && (
                <div className="flex flex-wrap gap-3">
                    <Button
                        type="submit"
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
                . If an app frame has no link, add a path prefix.
            </p>
            {preview.frames.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                    The latest event has no app frames.
                </p>
            ) : (
                <ul className="flex flex-col divide-y divide-edge rounded-lg border border-border">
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
 * The repository link of a project and a preview of the code links of the
 * latest event. The server builds each link. A link opens only an `https://`
 * URL.
 */
export function RepositoryLinkForm({
    projectId,
    repository,
    canUpdate,
}: RepositoryLinkFormProps) {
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
                canUpdate={canUpdate}
            />
            {repository.preview && <Preview preview={repository.preview} />}
        </div>
    );
}
