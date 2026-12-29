import { useForm } from '@inertiajs/react';
import type { RefObject } from 'react';

import { Field } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { TrackerSection } from '@/components/integrations/TrackerSection';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import { destroy, store, update } from '@/routes/integrations/shortcut';
import type { ShortcutIntegration } from '@/types/integrations';

const TOKEN_HINT =
    'Make an API token in Shortcut, under Settings, API tokens. Shortcut shows the person who made the token as the requester of each story.';

function ConnectShortcutForm() {
    const form = useForm({ api_token: '' });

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
                name="api_token"
                label="Shortcut API token"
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
                    Connect Shortcut
                </Button>
            </div>
        </form>
    );
}

function ShortcutSettingsForm({ shortcut }: { shortcut: ShortcutIntegration }) {
    const form = useForm({
        api_token: '',
        default_team_id: shortcut.default_team_id ?? '',
    });

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                form.submit(update(), {
                    preserveScroll: true,
                    onSuccess: () => form.reset('api_token'),
                });
            }}
        >
            <SelectField
                name="default_team_id"
                label="Team of new stories"
                value={form.data.default_team_id}
                onChange={(event) =>
                    form.setData('default_team_id', event.target.value)
                }
                hint="A new story starts in the default state of the workflow of the team."
                error={form.errors.default_team_id}
            >
                <NativeSelectOption value="">No team</NativeSelectOption>
                {shortcut.teams.map((team) => (
                    <NativeSelectOption key={team.id} value={team.id}>
                        {team.name}
                    </NativeSelectOption>
                ))}
            </SelectField>
            <Field
                name="api_token"
                label="New Shortcut API token (optional)"
                type="password"
                autoComplete="off"
                spellCheck={false}
                value={form.data.api_token}
                onChange={(event) =>
                    form.setData('api_token', event.target.value)
                }
                hint="Leave it empty to keep the stored token. Mothtrap checks the token with Shortcut when you save."
                error={form.errors.api_token}
            />
            <div>
                <Button type="submit" loading={form.processing}>
                    Save Shortcut settings
                </Button>
            </div>
        </form>
    );
}

type ShortcutSectionProps = {
    shortcut: ShortcutIntegration | null;
    canConnect: boolean;
    /** The element that gets the focus after the removal dialog closes. */
    fallbackFocus: RefObject<HTMLElement | null>;
};

/** The Shortcut connection of the organization, and the team of new stories. */
export function ShortcutSection({
    shortcut,
    canConnect,
    fallbackFocus,
}: ShortcutSectionProps) {
    const team = shortcut?.teams.find(
        (item) => item.id === shortcut.default_team_id,
    );

    return (
        <TrackerSection
            name="Shortcut"
            secretNoun="token"
            description="Connect Shortcut with one API token for the organization. Then members create Shortcut stories from the issue page."
            connection={
                shortcut && {
                    workspace: shortcut.workspace,
                    secretLast4: shortcut.token_last4,
                    author: shortcut.member_name
                        ? `Shortcut shows ${shortcut.member_name} as the requester of each story.`
                        : null,
                    destination: team
                        ? `New stories go to ${team.name}.`
                        : 'New stories have no team.',
                    lastError: shortcut.last_error,
                }
            }
            canConnect={canConnect}
            connectForm={<ConnectShortcutForm />}
            settingsForm={
                shortcut && <ShortcutSettingsForm shortcut={shortcut} />
            }
            removeRoute={() => destroy()}
            fallbackFocus={fallbackFocus}
        />
    );
}
