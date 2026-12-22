import { useForm } from '@inertiajs/react';
import type { RefObject } from 'react';

import { Banner } from '@/components/common/Banner';
import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { EmptyState } from '@/components/common/EmptyState';
import { Field } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import { useConfirmRemoval } from '@/hooks/use-confirm-removal';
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

/**
 * The Linear connection of the organization: the workspace, the last 4
 * characters of the key and the team of new tickets. An owner or an admin
 * connects Linear, changes the team or the key, and removes the connection.
 * A member sees the state only.
 */
export function LinearSection({
    linear,
    canConnect,
    fallbackFocus,
}: LinearSectionProps) {
    const removal = useConfirmRemoval(() => destroy());
    const team =
        linear?.teams.find((item) => item.id === linear.default_team_id) ??
        null;

    return (
        <section
            aria-labelledby="linear-heading"
            className="flex flex-col gap-6"
        >
            <div className="flex flex-col gap-1">
                <h2 id="linear-heading" className="text-base font-semibold">
                    Linear
                </h2>
                <p className="text-muted-foreground sm:text-sm">
                    Connect Linear with one API key for the organization. Then
                    members create Linear issues from the issue page.
                </p>
            </div>

            {linear === null &&
                (canConnect ? (
                    <ConnectLinearForm />
                ) : (
                    <EmptyState
                        variant="permission"
                        title="Linear is not connected."
                        description="Ask an admin of the organization to connect Linear."
                    />
                ))}

            {linear !== null && (
                <div className="flex flex-col gap-6 rounded-xl bg-card p-4 shadow-sm ring-1 ring-edge">
                    <div className="flex flex-wrap items-start justify-between gap-4">
                        <div className="flex min-w-0 flex-col gap-1">
                            <h3 className="font-medium wrap-anywhere">
                                {linear.workspace}
                            </h3>
                            <p className="text-sm text-muted-foreground">
                                Key ending in{' '}
                                <span className="font-mono">
                                    {linear.key_last4}
                                </span>
                                {linear.viewer_name &&
                                    `. Linear shows ${linear.viewer_name} as the author of each ticket.`}
                            </p>
                            <p className="text-sm text-muted-foreground">
                                {team
                                    ? `New tickets go to ${teamLabel(team)}.`
                                    : 'No team of new tickets.'}
                            </p>
                        </div>
                        {canConnect && (
                            <Button
                                size="sm"
                                variant="outline"
                                onClick={() => removal.ask(linear)}
                            >
                                Remove Linear
                            </Button>
                        )}
                    </div>
                    {linear.last_error && (
                        <Banner variant="destructive" title="Reconnect Linear">
                            {canConnect
                                ? `${linear.last_error} Paste a new key, then save.`
                                : `${linear.last_error} Ask an admin of the organization to reconnect Linear.`}
                        </Banner>
                    )}
                    {canConnect && <LinearSettingsForm linear={linear} />}
                </div>
            )}

            <ConfirmDialog
                {...removal.dialog}
                fallbackFocus={fallbackFocus}
                title={`Remove the Linear workspace ${linear?.workspace ?? ''}?`}
                description="Mothtrap deletes the stored key. The tickets stay in Linear, and their links stay on the issues."
                confirmLabel="Remove Linear"
            />
        </section>
    );
}
