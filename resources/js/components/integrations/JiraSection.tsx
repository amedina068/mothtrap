import { useForm } from '@inertiajs/react';
import type { RefObject } from 'react';

import { Field } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { TrackerSection } from '@/components/integrations/TrackerSection';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import { destroy, store, update } from '@/routes/integrations/jira';
import type { JiraIntegration, JiraProject } from '@/types/integrations';

const TOKEN_HINT =
    'Make a token with no scopes in your Atlassian account, under Security, API tokens. Atlassian ends each token after one year at most. Jira shows the person who made the token as the reporter of each issue.';

/** The text of a project, for example "Shop (SHOP)". */
function projectLabel(project: JiraProject): string {
    return `${project.name} (${project.key})`;
}

function ConnectJiraForm() {
    const form = useForm({ site: '', email: '', api_token: '' });

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                form.submit(store(), {
                    preserveScroll: true,
                    onSuccess: () => form.reset(),
                });
            }}
        >
            <Field
                name="site"
                label="Jira site"
                placeholder="acme.atlassian.net"
                autoComplete="off"
                autoCapitalize="none"
                spellCheck={false}
                value={form.data.site}
                onChange={(event) => form.setData('site', event.target.value)}
                hint="Mothtrap connects to Jira Cloud only."
                error={form.errors.site}
            />
            <Field
                name="email"
                label="Atlassian account email"
                type="email"
                autoComplete="off"
                spellCheck={false}
                value={form.data.email}
                onChange={(event) => form.setData('email', event.target.value)}
                error={form.errors.email}
            />
            <Field
                name="api_token"
                label="Atlassian API token"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={form.data.api_token}
                onChange={(event) =>
                    form.setData('api_token', event.target.value)
                }
                hint={TOKEN_HINT}
                error={form.errors.api_token}
            />
            <div>
                <Button type="submit" loading={form.processing}>
                    Connect Jira
                </Button>
            </div>
        </form>
    );
}

function JiraSettingsForm({ jira }: { jira: JiraIntegration }) {
    const form = useForm({
        api_token: '',
        project_id: jira.project_id ?? '',
        issue_type_id: jira.issue_type_id ?? '',
    });
    // Each project has its own types. Mothtrap knows the types of the saved
    // project only, and it picks the type of another project on the save.
    const isSavedProject =
        jira.project_id !== null && form.data.project_id === jira.project_id;

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                form.submit(update(), {
                    preserveScroll: true,
                    onSuccess: (page) => {
                        // The save picks the type of a new project.
                        const saved = page.props.jira as JiraIntegration | null;

                        form.setData({
                            api_token: '',
                            project_id: saved?.project_id ?? '',
                            issue_type_id: saved?.issue_type_id ?? '',
                        });
                    },
                });
            }}
        >
            <SelectField
                name="project_id"
                label="Project of new issues"
                value={form.data.project_id}
                onChange={(event) => {
                    const projectId = event.target.value;

                    form.setData((data) => ({
                        ...data,
                        project_id: projectId,
                        issue_type_id:
                            projectId === jira.project_id
                                ? (jira.issue_type_id ?? '')
                                : '',
                    }));
                }}
                hint={
                    isSavedProject
                        ? undefined
                        : 'Mothtrap uses the type "Bug" when the project has it. After you save, you can pick another type.'
                }
                error={form.errors.project_id}
            >
                {jira.project_id === null && (
                    <NativeSelectOption value="" disabled>
                        Pick a project
                    </NativeSelectOption>
                )}
                {jira.projects.map((project) => (
                    <NativeSelectOption key={project.id} value={project.id}>
                        {projectLabel(project)}
                    </NativeSelectOption>
                ))}
            </SelectField>
            {isSavedProject && (
                <SelectField
                    name="issue_type_id"
                    label="Type of new issues"
                    value={form.data.issue_type_id}
                    onChange={(event) =>
                        form.setData('issue_type_id', event.target.value)
                    }
                    error={form.errors.issue_type_id}
                >
                    {jira.issue_types.map((type) => (
                        <NativeSelectOption key={type.id} value={type.id}>
                            {type.name}
                        </NativeSelectOption>
                    ))}
                </SelectField>
            )}
            <Field
                name="api_token"
                label="New Atlassian API token (optional)"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={form.data.api_token}
                onChange={(event) =>
                    form.setData('api_token', event.target.value)
                }
                hint="Leave it empty to keep the stored token. The new token must be of the same Atlassian account."
                error={form.errors.api_token}
            />
            <div>
                <Button type="submit" loading={form.processing}>
                    Save Jira settings
                </Button>
            </div>
        </form>
    );
}

/** Where a new issue goes, for example "New issues go to Shop (SHOP) as Bug." */
function destination(jira: JiraIntegration): string {
    const project = jira.projects.find((item) => item.id === jira.project_id);
    const type = jira.issue_types.find(
        (item) => item.id === jira.issue_type_id,
    );

    if (!project || !type) {
        return 'Pick a project to create Jira issues.';
    }

    return `New issues go to ${projectLabel(project)} as ${type.name}.`;
}

type JiraSectionProps = {
    jira: JiraIntegration | null;
    canConnect: boolean;
    /** The element that gets the focus after the removal dialog closes. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/** The Jira connection of the organization, and the project of new issues. */
export function JiraSection({
    jira,
    canConnect,
    fallbackFocus,
}: JiraSectionProps) {
    return (
        <TrackerSection
            name="Jira"
            secretNoun="token"
            description="Connect a Jira Cloud site with one API token for the organization. Then members create Jira issues from the issue page."
            connection={
                jira && {
                    workspace: jira.site,
                    secretLast4: jira.token_last4,
                    author: jira.member_name
                        ? `Jira shows ${jira.member_name} as the reporter of each issue.`
                        : null,
                    destination: destination(jira),
                    lastError: jira.last_error,
                }
            }
            canConnect={canConnect}
            connectForm={<ConnectJiraForm />}
            settingsForm={jira && <JiraSettingsForm jira={jira} />}
            removeRoute={() => destroy()}
            fallbackFocus={fallbackFocus}
        />
    );
}
