import { Head, Link, useForm } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Advanced } from '@/components/common/Advanced';
import { Field } from '@/components/common/Field';
import { DeleteProjectDialog } from '@/components/projects/settings/DeleteProjectDialog';
import { EnvironmentList } from '@/components/projects/settings/EnvironmentList';
import { PiiRules } from '@/components/projects/settings/PiiRules';
import { PlatformField } from '@/components/projects/settings/PlatformField';
import { ProjectAccessForm } from '@/components/projects/settings/ProjectAccessForm';
import { RepositoryLinkForm } from '@/components/projects/settings/RepositoryLinkForm';
import { Section } from '@/components/projects/settings/Section';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import { eventCount, formatNumber } from '@/lib/format';
import { index as discardedIndex } from '@/routes/projects/discarded-groups';
import { index as issuesIndex } from '@/routes/projects/issues';
import { edit as settingsEdit, update } from '@/routes/projects/settings';
import type {
    GithubRepositories,
    PlatformOption,
    ProjectEnvironment,
    ProjectSettings,
    RepositorySettings,
} from '@/types/projects';
import type { ProjectAccess } from '@/types/teams';

type SettingsProps = {
    project: ProjectSettings;
    platforms: PlatformOption[];
    /** The limit when the key and the project have none. Null is no limit. */
    default_rate_limit: number | null;
    access: ProjectAccess;
    environments: ProjectEnvironment[];
    /** The number of environments that `environments` does not have. */
    omitted_environments: number;
    /** Deferred: undefined until the second request loads it. */
    repository?: RepositorySettings;
    /** Deferred in its own group: the repositories of the GitHub App. */
    github?: GithubRepositories | null;
    can: { update: boolean; delete: boolean };
};

/** The form values of the saved settings. The number fields keep their text. */
function savedValues(project: ProjectSettings) {
    return {
        name: project.name,
        platform: project.platform,
        event_retention_days: String(project.event_retention_days),
        rate_limit_per_minute: String(project.rate_limit_per_minute ?? ''),
        issue_limit_per_minute: String(project.issue_limit_per_minute ?? ''),
        scrub_defaults: project.scrub_defaults,
        scrub_rules: project.scrub_rules,
        scrub_allow: project.scrub_allow,
        hide_emails: project.hide_emails,
    };
}

/** The name has its own save button, so a rename needs no other setting. */
function NameForm({
    project,
    canUpdate,
}: {
    project: ProjectSettings;
    canUpdate: boolean;
}) {
    const form = useForm({ name: project.name });

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                // The server saves all the settings together.
                form.transform((data) => ({
                    ...savedValues(project),
                    ...data,
                }));
                form.submit(update(project.id), {
                    preserveScroll: true,
                    onSuccess: () => form.setDefaults(),
                });
            }}
        >
            <Field
                name="name"
                label="Name"
                value={form.data.name}
                onChange={(event) => form.setData('name', event.target.value)}
                error={form.errors.name}
                disabled={!canUpdate}
                maxLength={255}
                autoComplete="off"
            />
            {canUpdate && (
                <div>
                    <Button
                        type="submit"
                        loading={form.processing}
                        disabled={!form.isDirty}
                    >
                        Save the name
                    </Button>
                </div>
            )}
        </form>
    );
}

/** `password, token and 2 more`. */
function shortList(names: string[]): string {
    const more = names.length - 3;

    return more > 0
        ? `${names.slice(0, 3).join(', ')} and ${more} more`
        : names.join(', ');
}

/**
 * True when the own rule hides each spelling of the allowed key. The key
 * `user_token` also allows `userToken`, which the rule `user_token` does
 * not hide, and the rule `token` does.
 */
function hides(rule: string, allowed: string): boolean {
    const normal = (name: string) => name.toLowerCase().replace(/[-\s]/g, '_');
    const name = normal(allowed);

    return [name, name.replaceAll('_', '')].every((spelling) =>
        spelling.includes(normal(rule)),
    );
}

/**
 * What the filter hides. With an allowed key, the text does not say that
 * passwords are hidden, because the key can have one. An own rule wins over
 * an allowed key. If the default rules are off, only the own rules work.
 */
function filterSummary(project: ProjectSettings): string {
    const { scrub_rules: rules, scrub_allow: allowed } = project;

    if (!project.scrub_defaults) {
        return rules.length === 0
            ? 'Passwords and tokens are not hidden.'
            : `The default filter rules are off. Hidden: only keys with ${shortList(rules)}.`;
    }

    const shown = allowed.filter(
        (name) => !rules.some((rule) => hides(rule, name)),
    );

    return [
        shown.length === 0
            ? 'Passwords and tokens are hidden.'
            : `The default filter rules are on. Not hidden: ${shortList(shown)}.`,
        project.hide_emails && 'Email addresses are hidden.',
        rules.length > 0 &&
            `${rules.length} own ${rules.length === 1 ? 'filter rule' : 'filter rules'}.`,
    ]
        .filter(Boolean)
        .join(' ');
}

const OVER_THE_LIMIT = 'Over the limit, the SDK gets 429 with Retry-After.';

/** The present values of the closed part, in short sentences. */
function advancedSummary(
    project: ProjectSettings,
    defaultRateLimit: number | null,
): string {
    const rate = project.rate_limit_per_minute ?? defaultRateLimit;
    const perIssue = project.issue_limit_per_minute;
    const days = project.event_retention_days;

    return [
        `Events stay ${formatNumber(days)} ${days === 1 ? 'day' : 'days'}.`,
        rate === null
            ? 'No rate limit.'
            : `At most ${eventCount(rate)} each minute.`,
        perIssue === null
            ? 'No limit for each issue.'
            : `At most ${formatNumber(perIssue)} for each issue.`,
        filterSummary(project),
    ]
        .filter(Boolean)
        .join(' ');
}

/** One group of fields in the closed part. */
function Group({
    title,
    description,
    children,
}: {
    title: string;
    description?: string;
    children: ReactNode;
}) {
    return (
        <div className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
                <h3 className="text-sm font-semibold">{title}</h3>
                {description && (
                    <p className="text-muted-foreground sm:text-sm">
                        {description}
                    </p>
                )}
            </div>
            {children}
        </div>
    );
}

function AdvancedForm({
    project,
    platforms,
    defaultRateLimit,
    canUpdate,
}: {
    project: ProjectSettings;
    platforms: PlatformOption[];
    defaultRateLimit: number | null;
    canUpdate: boolean;
}) {
    const { name, ...saved } = savedValues(project);
    const form = useForm(saved);
    const errors: Partial<Record<string, string>> = form.errors;
    // The first error of a list, or of one of its items.
    const listError = (field: string): string | undefined =>
        errors[field] ??
        Object.entries(errors).find(([key]) =>
            key.startsWith(`${field}.`),
        )?.[1];
    const disabled = !canUpdate;

    return (
        <Advanced
            id="advanced-heading"
            summary={advancedSummary(project, defaultRateLimit)}
            hasError={Object.keys(errors).length > 0}
        >
            <form
                noValidate
                className="flex flex-col gap-10"
                onSubmit={(event) => {
                    event.preventDefault();
                    form.transform((data) => ({ ...data, name }));
                    form.submit(update(project.id), {
                        preserveScroll: true,
                        onSuccess: () => form.setDefaults(),
                    });
                }}
            >
                <Group title="Events">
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
                            placeholder={
                                defaultRateLimit === null
                                    ? 'No limit'
                                    : `${formatNumber(defaultRateLimit)} (default)`
                            }
                            value={form.data.rate_limit_per_minute}
                            onChange={(event) =>
                                form.setData(
                                    'rate_limit_per_minute',
                                    event.target.value,
                                )
                            }
                            hint={
                                defaultRateLimit === null
                                    ? OVER_THE_LIMIT
                                    : `To accept more events, type a higher number. ${OVER_THE_LIMIT}`
                            }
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
                            hint="Over the limit, Mothtrap counts the events of the issue but does not store their details. Keep this limit lower than the rate limit."
                            error={form.errors.issue_limit_per_minute}
                            disabled={disabled}
                        />
                    </div>
                </Group>

                <Group
                    title="Personal data"
                    description="Personal data can identify a person. Mothtrap hides it before it stores an event."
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
                </Group>

                <Group title="Platform">
                    <PlatformField
                        value={form.data.platform}
                        onChange={(value) => form.setData('platform', value)}
                        platforms={platforms}
                        error={form.errors.platform}
                        disabled={disabled}
                    />
                </Group>

                <Group title="Project id">
                    <p className="text-muted-foreground sm:text-sm">
                        The REST API and the CLI accept the id{' '}
                        <span className="font-mono text-foreground">
                            {project.id}
                        </span>
                        .
                    </p>
                </Group>

                {canUpdate && (
                    <div>
                        <Button
                            type="submit"
                            variant="secondary"
                            loading={form.processing}
                            disabled={!form.isDirty}
                        >
                            Save the advanced settings
                        </Button>
                    </div>
                )}
            </form>
        </Advanced>
    );
}

export default function Settings({
    project,
    platforms,
    default_rate_limit: defaultRateLimit,
    access,
    environments,
    omitted_environments,
    repository,
    github,
    can,
}: SettingsProps) {
    return (
        <AppLayout
            breadcrumbs={[
                { title: project.name, href: issuesIndex(project.id) },
                { title: 'Settings', href: settingsEdit(project.id) },
            ]}
        >
            <Head title={`Settings - ${project.name}`} />

            <div className="flex max-w-2xl flex-col gap-12">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">Project settings</h1>
                    {!can.update && (
                        <p className="text-muted-foreground sm:text-sm">
                            Only an admin or an owner can change these settings.
                        </p>
                    )}
                </div>

                <NameForm project={project} canUpdate={can.update} />

                <Section
                    id="repository-heading"
                    title="Repository"
                    description="Open each frame of a stack trace on GitHub. A private repository also works, because your browser uses your GitHub login."
                >
                    <RepositoryLinkForm
                        projectId={project.id}
                        repository={repository}
                        github={github}
                        canUpdate={can.update}
                    />
                </Section>

                <Section id="access-heading" title="Who can see this project">
                    <ProjectAccessForm
                        projectId={project.id}
                        access={access}
                        canUpdate={can.update}
                    />
                </Section>

                <Section
                    id="environments-heading"
                    title="Environments"
                    description="Turn off an environment to hide it from the filters. Its events stay."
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
                    description="Mothtrap counts the events of these errors and does not store them."
                >
                    <div>
                        <Button asChild variant="outline">
                            <Link href={discardedIndex(project.id)}>
                                View the discarded errors
                            </Link>
                        </Button>
                    </div>
                </Section>

                <AdvancedForm
                    project={project}
                    platforms={platforms}
                    defaultRateLimit={defaultRateLimit}
                    canUpdate={can.update}
                />

                {can.delete && (
                    <Section
                        id="delete-heading"
                        title="Delete the project"
                        description="This deletes the keys, the issues, the events and the alert rules. Your app can then send no events."
                    >
                        <DeleteProjectDialog project={project} />
                    </Section>
                )}
            </div>
        </AppLayout>
    );
}
