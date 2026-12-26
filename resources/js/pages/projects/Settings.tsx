import { Head, Link, useForm } from '@inertiajs/react';

import { Field } from '@/components/common/Field';
import { DeleteProjectDialog } from '@/components/projects/settings/DeleteProjectDialog';
import { EnvironmentList } from '@/components/projects/settings/EnvironmentList';
import { GeneralForm } from '@/components/projects/settings/GeneralForm';
import { PiiRules } from '@/components/projects/settings/PiiRules';
import { RepositoryLinkForm } from '@/components/projects/settings/RepositoryLinkForm';
import { Section } from '@/components/projects/settings/Section';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import { index as discardedIndex } from '@/routes/projects/discarded-groups';
import { update } from '@/routes/projects/settings';
import type {
    GithubRepositories,
    PlatformOption,
    ProjectEnvironment,
    ProjectSettings,
    RepositorySettings,
} from '@/types/projects';

type SettingsProps = {
    project: ProjectSettings;
    platforms: PlatformOption[];
    environments: ProjectEnvironment[];
    /** The number of environments that `environments` does not have. */
    omitted_environments: number;
    /** Deferred: undefined until the second request loads it. */
    repository?: RepositorySettings;
    /** Deferred in its own group: the repositories of the GitHub App. */
    github?: GithubRepositories | null;
    can: { update: boolean; delete: boolean };
};

function SettingsForm({
    project,
    platforms,
    canUpdate,
}: {
    project: ProjectSettings;
    platforms: PlatformOption[];
    canUpdate: boolean;
}) {
    // The number fields keep their text. An empty limit is null on the
    // server.
    const form = useForm({
        name: project.name,
        platform: project.platform,
        event_retention_days: String(project.event_retention_days),
        rate_limit_per_minute: String(project.rate_limit_per_minute ?? ''),
        issue_limit_per_minute: String(project.issue_limit_per_minute ?? ''),
        scrub_defaults: project.scrub_defaults,
        scrub_rules: project.scrub_rules,
        scrub_allow: project.scrub_allow,
        hide_emails: project.hide_emails,
    });
    const errors: Partial<Record<string, string>> = form.errors;
    // The first error of a list, or of one of its items.
    const listError = (name: string): string | undefined =>
        errors[name] ??
        Object.entries(errors).find(([key]) => key.startsWith(`${name}.`))?.[1];
    const disabled = !canUpdate;

    return (
        <form
            noValidate
            className="flex flex-col gap-12"
            onSubmit={(event) => {
                event.preventDefault();
                form.submit(update(project.id), {
                    preserveScroll: true,
                    onSuccess: () => form.setDefaults(),
                });
            }}
        >
            <Section id="general-heading" title="General">
                <GeneralForm
                    data={form.data}
                    errors={form.errors}
                    onChange={(field, value) => form.setData(field, value)}
                    platforms={platforms}
                    disabled={disabled}
                />
                <div className="grid items-start gap-6 sm:grid-cols-2">
                    <Field
                        name="event_retention_days"
                        id="retention"
                        label="Event retention (days)"
                        type="number"
                        inputMode="numeric"
                        min={1}
                        max={3650}
                        value={form.data.event_retention_days}
                        onChange={(event) =>
                            form.setData(
                                'event_retention_days',
                                event.target.value,
                            )
                        }
                        hint="Older events are deleted each night. The issues and the counts stay."
                        error={form.errors.event_retention_days}
                        disabled={disabled}
                    />
                    <Field
                        name="rate_limit_per_minute"
                        id="rate-limit"
                        label="Rate limit (events each minute)"
                        type="number"
                        inputMode="numeric"
                        min={1}
                        placeholder="No limit"
                        value={form.data.rate_limit_per_minute}
                        onChange={(event) =>
                            form.setData(
                                'rate_limit_per_minute',
                                event.target.value,
                            )
                        }
                        hint="Over the limit, the SDK gets 429 with Retry-After."
                        error={form.errors.rate_limit_per_minute}
                        disabled={disabled}
                    />
                    <Field
                        name="issue_limit_per_minute"
                        id="issue-limit"
                        label="Limit for each issue (events each minute)"
                        type="number"
                        inputMode="numeric"
                        min={1}
                        placeholder="No limit"
                        value={form.data.issue_limit_per_minute}
                        onChange={(event) =>
                            form.setData(
                                'issue_limit_per_minute',
                                event.target.value,
                            )
                        }
                        hint="Over the limit, Mothtrap counts the events of the issue but does not store their details. They do not use the rate limit. Keep this limit lower than the rate limit."
                        error={form.errors.issue_limit_per_minute}
                        disabled={disabled}
                    />
                </div>
            </Section>

            <Section
                id="pii-heading"
                title="Personal data (PII)"
                description="Personal data can identify a person. The ingest removes passwords, tokens and card numbers before it stores an event."
            >
                <PiiRules
                    useDefaults={form.data.scrub_defaults}
                    rules={form.data.scrub_rules}
                    onDefaultsChange={(value) =>
                        form.setData('scrub_defaults', value)
                    }
                    onRulesChange={(rules) =>
                        form.setData('scrub_rules', rules)
                    }
                    hideEmails={form.data.hide_emails}
                    onHideEmailsChange={(value) =>
                        form.setData('hide_emails', value)
                    }
                    error={listError('scrub_rules')}
                    allowed={form.data.scrub_allow}
                    onAllowedChange={(names) =>
                        form.setData('scrub_allow', names)
                    }
                    allowedError={listError('scrub_allow')}
                    disabled={disabled}
                />
            </Section>

            {canUpdate && (
                <div>
                    <Button
                        type="submit"
                        loading={form.processing}
                        disabled={!form.isDirty}
                    >
                        Save the settings
                    </Button>
                </div>
            )}
        </form>
    );
}

export default function Settings({
    project,
    platforms,
    environments,
    omitted_environments,
    repository,
    github,
    can,
}: SettingsProps) {
    return (
        <AppLayout>
            <Head title={`Settings - ${project.name}`} />

            <div className="flex max-w-2xl flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">Project settings</h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Project id{' '}
                        <span className="font-mono text-foreground">
                            {project.id}
                        </span>
                        . The REST API and the CLI accept this id.
                    </p>
                    {!can.update && (
                        <p className="text-muted-foreground sm:text-sm">
                            Only an admin or an owner can change these settings.
                        </p>
                    )}
                </div>

                <SettingsForm
                    project={project}
                    platforms={platforms}
                    canUpdate={can.update}
                />

                <Section
                    id="repository-heading"
                    title="Repository"
                    description="Link the GitHub repository of the app. Each app frame of a stack trace then opens its file and line on GitHub. Your browser opens the repository with your GitHub login, so a private repository works."
                >
                    <RepositoryLinkForm
                        projectId={project.id}
                        repository={repository}
                        github={github}
                        canUpdate={can.update}
                    />
                </Section>

                <Section
                    id="environments-heading"
                    title="Environments"
                    description="Turn off an environment to hide it from the issue filters. Its events stay."
                >
                    <EnvironmentList
                        projectId={project.id}
                        environments={environments}
                        omitted={omitted_environments}
                        canUpdate={can.update}
                    />
                </Section>

                <Section
                    id="discarded-heading"
                    title="Discarded errors"
                    description="The errors that you deleted and discarded. Mothtrap counts their events and does not store them."
                >
                    <div>
                        <Button asChild variant="outline">
                            <Link href={discardedIndex(project.id)}>
                                View the discarded errors
                            </Link>
                        </Button>
                    </div>
                </Section>

                {can.delete && (
                    <Section
                        id="delete-heading"
                        title="Delete the project"
                        description="This deletes the keys, the issues, the events and the alert rules of the project. The SDKs get 403 at once."
                    >
                        <DeleteProjectDialog project={project} />
                    </Section>
                )}
            </div>
        </AppLayout>
    );
}
