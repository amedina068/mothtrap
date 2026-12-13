import { Head, useForm } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Field } from '@/components/common/Field';
import {
    GeneralForm,
    type PlatformOption,
} from '@/components/projects/settings/GeneralForm';
import { PiiRules } from '@/components/projects/settings/PiiRules';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import { update } from '@/routes/projects/settings';

type ProjectSettings = {
    id: number;
    name: string;
    slug: string;
    platform: string | null;
    event_retention_days: number;
    rate_limit_per_minute: number | null;
    scrub_defaults: boolean;
    scrub_rules: string[];
    grouping_version: number;
};

type Environment = { id: number; name: string; is_hidden: boolean };

type SettingsProps = {
    project: ProjectSettings;
    platforms: PlatformOption[];
    environments: Environment[];
    can: { update: boolean; delete: boolean };
};

/** One section of the page: an h2, a short description and its content. */
function Section({
    id,
    title,
    description,
    children,
}: {
    id: string;
    title: string;
    description?: ReactNode;
    children: ReactNode;
}) {
    return (
        <section aria-labelledby={id} className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
                <h2 id={id} className="text-base font-semibold">
                    {title}
                </h2>
                {description && (
                    <p className="text-muted-foreground sm:text-sm">
                        {description}
                    </p>
                )}
            </div>
            {children}
        </section>
    );
}

function SettingsForm({
    project,
    platforms,
    canUpdate,
}: {
    project: ProjectSettings;
    platforms: PlatformOption[];
    canUpdate: boolean;
}) {
    // The number fields keep their text. An empty rate limit is null on
    // the server.
    const form = useForm({
        name: project.name,
        platform: project.platform ?? 'other',
        event_retention_days: String(project.event_retention_days),
        rate_limit_per_minute: String(project.rate_limit_per_minute ?? ''),
        scrub_defaults: project.scrub_defaults,
        scrub_rules: project.scrub_rules,
    });
    const errors: Partial<Record<string, string>> = form.errors;
    const ruleError =
        errors.scrub_rules ??
        Object.entries(errors).find(([key]) =>
            key.startsWith('scrub_rules.'),
        )?.[1];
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
                </div>
                <div className="grid gap-1">
                    <h3 className="text-sm font-medium text-foreground">
                        Grouping version{' '}
                        <span className="font-mono text-[0.8125rem]">
                            v{project.grouping_version}
                        </span>
                    </h3>
                    <p className="text-sm text-muted-foreground">
                        rustybar puts the events with the same fingerprint in
                        one issue. The fingerprint comes from the error type and
                        the stack trace. New issues use this version. A new
                        version does not split the existing issues.
                    </p>
                </div>
            </Section>

            <Section
                id="pii-heading"
                title="Personal data (PII)"
                description="Personal data is data that can identify a person, for example an email address. The ingest removes these values before it stores an event."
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
                    error={ruleError}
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

export default function Settings({ project, platforms, can }: SettingsProps) {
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
                        . The id is the last part of the DSN.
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
            </div>
        </AppLayout>
    );
}
