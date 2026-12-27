import { useId, useState } from 'react';

import { FieldShell } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { Input } from '@/components/ui/input';
import { NativeSelectOption } from '@/components/ui/native-select';
import type { IssueFilters } from '@/lib/issue-filters';
import {
    ISSUE_SEEN,
    ISSUE_SEEN_LABELS,
    withIssueFilters,
} from '@/lib/issue-filters';

/** The URL has UTC. The input has the time of the browser. */
function toLocal(utc: string | null): string {
    if (utc === null) {
        return '';
    }

    const time = new Date(`${utc.length === 10 ? `${utc}T00:00` : utc}Z`);

    if (Number.isNaN(time.getTime())) {
        return '';
    }

    const offset = time.getTimezoneOffset() * 60_000;

    return new Date(time.getTime() - offset).toISOString().slice(0, 16);
}

function toUtc(local: string): string | null {
    const time = new Date(local);

    return local === '' || Number.isNaN(time.getTime())
        ? null
        : time.toISOString().slice(0, 16);
}

type TimeControlsProps = {
    filters: IssueFilters;
    onChange: (next: IssueFilters) => void;
};

/**
 * The "Last seen" filter: a fixed time before now, or a range with a start
 * and an end.
 */
export function TimeControls({ filters, onChange }: TimeControlsProps) {
    const seenId = useId();
    const fromId = useId();
    const toId = useId();
    const [custom, setCustom] = useState(false);
    const isRange = filters.from !== null || filters.to !== null;
    const showRange = isRange || (custom && filters.seen === null);

    function select(value: string): void {
        setCustom(value === 'custom');

        if (value === 'custom') {
            if (filters.seen !== null) {
                onChange(withIssueFilters(filters, { seen: null }));
            }

            return;
        }

        onChange(
            withIssueFilters(filters, {
                seen: ISSUE_SEEN.find((seen) => seen === value) ?? null,
                from: null,
                to: null,
            }),
        );
    }

    function range(id: string, label: string, key: 'from' | 'to') {
        return (
            <FieldShell id={id} label={label}>
                {(control) => (
                    <Input
                        // A new value from the URL replaces the text.
                        key={filters[key] ?? ''}
                        {...control}
                        type="datetime-local"
                        defaultValue={toLocal(filters[key])}
                        className="md:w-52"
                        onBlur={(event) => {
                            const value = toUtc(event.target.value);

                            if (value !== filters[key]) {
                                onChange(
                                    withIssueFilters(filters, {
                                        [key]: value,
                                        seen: null,
                                    }),
                                );
                            }
                        }}
                        onKeyDown={(event) => {
                            if (event.key === 'Enter') {
                                event.currentTarget.blur();
                            }
                        }}
                    />
                )}
            </FieldShell>
        );
    }

    return (
        <>
            <SelectField
                name="seen"
                id={seenId}
                label="Last seen"
                value={showRange ? 'custom' : (filters.seen ?? '')}
                className="md:w-40"
                onChange={(event) => select(event.target.value)}
            >
                <NativeSelectOption value="">Any time</NativeSelectOption>
                {ISSUE_SEEN.map((seen) => (
                    <NativeSelectOption key={seen} value={seen}>
                        {ISSUE_SEEN_LABELS[seen]}
                    </NativeSelectOption>
                ))}
                <NativeSelectOption value="custom">
                    Custom range
                </NativeSelectOption>
            </SelectField>
            {showRange && range(fromId, 'From', 'from')}
            {showRange && range(toId, 'To', 'to')}
        </>
    );
}
