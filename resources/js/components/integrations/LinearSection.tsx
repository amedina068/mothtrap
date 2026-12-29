import { useForm } from '@inertiajs/react';
import type { RefObject } from 'react';

import { Field } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { TrackerSection } from '@/components/integrations/TrackerSection';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import { destroy, store, update } from '@/routes/integrations/linear';
import type { LinearIntegration, LinearTeam } from '@/types/integrations';

const KEY_HINT =
    'Make a personal API key in Linear, under Settings, Security and access. Linear shows the person who made the key as the author of each ticket.';

/** The text of a team, for example "Engineering (ENG)". */
export function teamLabel(team: LinearTeam): string {
    return `${team.name} (${team.key})`;
}

function ConnectLinearForm() {
    const form = useForm({ api_key: '' });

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
                name="api_key"
                label="Linear API key"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={form.data.api_key}
                onChange={(event) =>
                    form.setData('api_key', event.target.value)
                }
                hint={KEY_HINT}
                error={form.errors.api_key}
            />
            <div>
                <Button type="submit" loading={form.processing}>
                    Connect Linear
                </Button>
            </div>
        </form>
    );
}

function LinearSettingsForm({ linear }: { linear: LinearIntegration }) {
    const form = useForm({
        api_key: '',
        default_team_id: linear.default_team_id ?? linear.teams[0]?.id ?? '',
    });

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                form.submit(update(), {
                    preserveScroll: true,
                    onSuccess: () => form.reset('api_key'),
                });
            }}
        >
            <SelectField
                name="default_team_id"
                label="Team of new tickets"
                value={form.data.default_team_id}
                onChange={(event) =>
                    form.setData('default_team_id', event.target.value)
                }
                error={form.errors.default_team_id}
            >
                {linear.teams.map((team) => (
                    <NativeSelectOption key={team.id} value={team.id}>
                        {teamLabel(team)}
                    </NativeSelectOption>
                ))}
            </SelectField>
            <Field
                name="api_key"
                label="New Linear API key (optional)"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={form.data.api_key}
                onChange={(event) =>
                    form.setData('api_key', event.target.value)
                }
                hint="Leave it empty to keep the stored key. Mothtrap checks the key with Linear when you save."
                error={form.errors.api_key}
            />
            <div>
                <Button type="submit" loading={form.processing}>
                    Save Linear settings
                </Button>
            </div>
        </form>
    );
}

type LinearSectionProps = {
    linear: LinearIntegration | null;
    canConnect: boolean;
    /** The element that gets the focus after the removal dialog closes. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/** The Linear connection of the organization, and the team of new tickets. */
export function LinearSection({
    linear,
    canConnect,
    fallbackFocus,
}: LinearSectionProps) {
    const team = linear?.teams.find(
        (item) => item.id === linear.default_team_id,
    );

    return (
        <TrackerSection
            name="Linear"
            secretNoun="key"
            description="Connect Linear with one API key for the organization. Then members create Linear issues from the issue page."
            connection={
                linear && {
                    workspace: linear.workspace,
                    secretLast4: linear.key_last4,
                    author: linear.viewer_name
                        ? `Linear shows ${linear.viewer_name} as the author of each ticket.`
                        : null,
                    destination: team
                        ? `New tickets go to ${teamLabel(team)}.`
                        : 'No team of new tickets.',
                    lastError: linear.last_error,
                }
            }
            canConnect={canConnect}
            connectForm={<ConnectLinearForm />}
            settingsForm={linear && <LinearSettingsForm linear={linear} />}
            removeRoute={() => destroy()}
            fallbackFocus={fallbackFocus}
        />
    );
}
