import { Deferred, router } from '@inertiajs/react';
import { useId } from 'react';

import { SelectField } from '@/components/common/SelectField';
import { ReleaseCombobox } from '@/components/issues/list/ReleaseCombobox';
import { TimeControls } from '@/components/issues/list/TimeControls';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import type { IssueFilters } from '@/lib/issue-filters';
import {
    ISSUE_LEVEL_LABELS,
    ISSUE_LEVELS,
    withIssueFilters,
} from '@/lib/issue-filters';
import type { FilterOptions } from '@/types/issues';
import type { Member } from '@/types/members';

type FilterControlsProps = {
    filters: IssueFilters;
    /** The deferred `filters_options` prop. Undefined until it loads. */
    options: FilterOptions | undefined;
    /** The deferred `members` prop: the assignee choices. */
    members: Member[] | undefined;
    onChange: (next: IssueFilters) => void;
};

/**
 * The level, environment and release filters. The environment and release
 * choices are a deferred prop: while they load, and when they fail, those
 * two controls show only the active value and are disabled. A failure also
 * shows "Try again". The server puts the active value in the choices.
 */
export function FilterControls({
    filters,
    options,
    members,
    onChange,
}: FilterControlsProps) {
    const levelId = useId();
    const assigneeId = useId();
    const environmentId = useId();

    function controls(choices: FilterOptions | undefined, emptyText: string) {
        const active = (value: string | null) =>
            value === null ? [] : [value];
        const environments =
            choices?.environments ?? active(filters.environment);

        return (
            <>
                <SelectField
                    name="level"
                    id={levelId}
                    label="Level"
                    value={filters.level ?? ''}
                    className="md:w-36"
                    onChange={(event) =>
                        onChange(
                            withIssueFilters(filters, {
                                level:
                                    ISSUE_LEVELS.find(
                                        (level) => level === event.target.value,
                                    ) ?? null,
                            }),
                        )
                    }
                >
                    <NativeSelectOption value="">All levels</NativeSelectOption>
                    {ISSUE_LEVELS.map((level) => (
                        <NativeSelectOption key={level} value={level}>
                            {ISSUE_LEVEL_LABELS[level]}
                        </NativeSelectOption>
                    ))}
                </SelectField>
                <SelectField
                    name="environment"
                    id={environmentId}
                    label="Environment"
                    value={filters.environment ?? ''}
                    disabled={choices === undefined}
                    className="md:w-44"
                    onChange={(event) =>
                        onChange(
                            withIssueFilters(filters, {
                                environment: event.target.value || null,
                            }),
                        )
                    }
                >
                    <NativeSelectOption value="">
                        {choices === undefined ? emptyText : 'All environments'}
                    </NativeSelectOption>
                    {environments.map((environment) => (
                        <NativeSelectOption
                            key={environment}
                            value={environment}
                        >
                            {environment}
                        </NativeSelectOption>
                    ))}
                </SelectField>
                <ReleaseCombobox
                    value={filters.release}
                    releases={choices?.releases}
                    emptyText={emptyText}
                    onChange={(release) =>
                        onChange(withIssueFilters(filters, { release }))
                    }
                />
                <TimeControls filters={filters} onChange={onChange} />
                <SelectField
                    name="assignee"
                    id={assigneeId}
                    label="Assignee"
                    value={filters.assignee ?? ''}
                    className="md:w-44"
                    onChange={(event) =>
                        onChange(
                            withIssueFilters(filters, {
                                assignee: event.target.value || null,
                            }),
                        )
                    }
                >
                    <NativeSelectOption value="">Anyone</NativeSelectOption>
                    <NativeSelectOption value="me">
                        Assigned to me
                    </NativeSelectOption>
                    <NativeSelectOption value="none">Nobody</NativeSelectOption>
                    {(members ?? []).map((member) => (
                        <NativeSelectOption
                            key={member.id}
                            value={String(member.id)}
                        >
                            {member.name}
                        </NativeSelectOption>
                    ))}
                </SelectField>
            </>
        );
    }

    return (
        <Deferred
            data="filters_options"
            fallback={controls(undefined, 'Loading')}
            rescue={({ reloading }) => (
                <>
                    {controls(undefined, 'Not loaded')}
                    <p
                        role="status"
                        className="flex basis-full flex-wrap items-center gap-x-1 text-sm text-muted-foreground"
                    >
                        The environment and release choices did not load.
                        <Button
                            variant="link"
                            size="sm"
                            className="px-1"
                            loading={reloading}
                            onClick={() =>
                                router.reload({ only: ['filters_options'] })
                            }
                        >
                            Try again
                        </Button>
                    </p>
                </>
            )}
        >
            {controls(options, 'Loading')}
        </Deferred>
    );
}
