import { Link, useForm } from '@inertiajs/react';

import { CheckboxList } from '@/components/common/CheckboxList';
import { CheckboxRow } from '@/components/common/CheckboxRow';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { Button } from '@/components/ui/button';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { index as membersIndex } from '@/routes/members';
import { update } from '@/routes/projects/access';
import type { ProjectAccess } from '@/types/teams';

type ProjectAccessFormProps = {
    projectId: number;
    access: ProjectAccess;
    canUpdate: boolean;
};

const ONLY_MANAGERS = 'Only the owners and the admins can see this project.';

/** The saved access in one sentence, for a person who cannot change it. */
function accessSummary({ is_restricted, teams }: ProjectAccess): string {
    if (!is_restricted) {
        return 'Each member of the organization can see this project.';
    }

    const names = teams.filter((team) => team.selected).map(({ name }) => name);

    return names.length === 0
        ? ONLY_MANAGERS
        : `Only these teams, the owners and the admins can see this project: ${names.join(', ')}.`;
}

/** Selects who can see the project: each member, or only some teams. */
export function ProjectAccessForm({
    projectId,
    access,
    canUpdate,
}: ProjectAccessFormProps) {
    const form = useForm({
        is_restricted: access.is_restricted,
        team_ids: access.teams
            .filter((team) => team.selected)
            .map((team) => team.id),
    });
    const { failure, clear, handlers } = useSaveFailure();
    const { is_restricted: isRestricted, team_ids: teamIds } = form.data;

    if (!canUpdate) {
        return (
            <p className="wrap-anywhere text-muted-foreground sm:text-sm">
                {accessSummary(access)}
            </p>
        );
    }

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                clear();
                form.submit(update(projectId), {
                    preserveScroll: true,
                    preserveState: true,
                    onSuccess: () => form.setDefaults(),
                    ...handlers,
                });
            }}
        >
            <CheckboxRow
                id="access-restricted"
                label="Only some teams can see this project"
                hint="The owners and the admins see each project. The alerts still go to the channels of the project."
                checked={isRestricted}
                onChange={(checked) => form.setData('is_restricted', checked)}
            />
            {isRestricted && (
                <CheckboxList
                    id="access-team"
                    legend="Teams"
                    hint={teamIds.length === 0 ? ONLY_MANAGERS : undefined}
                    items={access.teams.map((team) => ({
                        id: team.id,
                        label: (
                            <>
                                {team.name}{' '}
                                <span className="text-muted-foreground tabular-nums">
                                    {team.members === 1
                                        ? '1 person'
                                        : `${team.members} people`}
                                </span>
                            </>
                        ),
                    }))}
                    selected={teamIds}
                    onChange={(ids) => form.setData('team_ids', ids)}
                    empty={
                        <>
                            No teams yet.{' '}
                            <Link
                                href={membersIndex()}
                                className="rounded-sm font-medium text-foreground underline underline-offset-2 focus-ring"
                            >
                                Make a team
                            </Link>
                        </>
                    }
                    error={form.errors.team_ids}
                />
            )}
            <SaveFailureBanner
                title="The access was not saved."
                failure={failure}
                processing={form.processing}
            />
            <div>
                <Button
                    type="submit"
                    loading={form.processing}
                    disabled={!form.isDirty}
                >
                    Save the access
                </Button>
            </div>
        </form>
    );
}
