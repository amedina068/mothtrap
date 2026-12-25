import { useState } from 'react';

import { EmptyState } from '@/components/common/EmptyState';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { useMutation } from '@/hooks/use-mutation';
import { moreEnvironments } from '@/lib/environments';
import { update } from '@/routes/projects/environments';
import type { ProjectEnvironment } from '@/types/projects';

type EnvironmentListProps = {
    projectId: number;
    environments: ProjectEnvironment[];
    /** The number of environments that the server does not send. */
    omitted: number;
    canUpdate: boolean;
};

/**
 * The environments of a project, each with a switch. A switch that is off
 * hides the environment from the issue filters. Its events stay.
 */
export function EnvironmentList({
    projectId,
    environments,
    omitted,
    canUpdate,
}: EnvironmentListProps) {
    const { run } = useMutation();
    // The new value of a switch while its request runs.
    const [pending, setPending] = useState<Record<number, boolean>>({});

    if (environments.length === 0) {
        return (
            <EmptyState
                title="No environments yet"
                description="An environment shows here after its first event. The environment option of the SDK sets it, for example production."
            />
        );
    }

    function toggle(environment: ProjectEnvironment, shown: boolean): void {
        const started = run(
            `environment-${environment.id}`,
            update({ project: projectId, environment: environment.id }),
            {
                data: { is_hidden: !shown },
                only: ['environments'],
                preserveState: true,
                onFinish: () =>
                    setPending((current) => {
                        const next = { ...current };
                        delete next[environment.id];

                        return next;
                    }),
            },
        );

        if (started) {
            setPending((current) => ({ ...current, [environment.id]: shown }));
        }
    }

    return (
        <>
            <ul className="flex flex-col divide-y divide-edge">
                {environments.map((environment) => {
                    const id = `environment-${environment.id}`;
                    const shown =
                        pending[environment.id] ?? !environment.is_hidden;

                    return (
                        <li
                            key={environment.id}
                            className="flex items-center gap-4 py-3"
                        >
                            <div className="grid min-w-0 flex-1 gap-1">
                                <Label
                                    htmlFor={id}
                                    className="block min-w-0"
                                    title={environment.name}
                                >
                                    <span className="block truncate font-mono">
                                        {environment.name}
                                    </span>
                                </Label>
                                <p
                                    id={`${id}-state`}
                                    className="text-sm text-muted-foreground"
                                >
                                    {shown
                                        ? 'Shown in the filters'
                                        : 'Hidden from the filters'}
                                </p>
                            </div>
                            <Switch
                                id={id}
                                checked={shown}
                                onCheckedChange={(checked) =>
                                    toggle(environment, checked)
                                }
                                disabled={!canUpdate}
                                aria-describedby={`${id}-state`}
                                // A larger hit area for a touch screen.
                                className="relative after:absolute after:-inset-3"
                            />
                        </li>
                    );
                })}
            </ul>
            {omitted > 0 && (
                <p className="mt-3 text-sm text-muted-foreground">
                    {moreEnvironments(omitted)}
                </p>
            )}
        </>
    );
}
