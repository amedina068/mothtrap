import { useEffect, useId, useRef, useState } from 'react';

import { FieldShell } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { Input } from '@/components/ui/input';
import { NativeSelectOption } from '@/components/ui/native-select';
import type { IssueFilters } from '@/lib/issue-filters';
import {
    ISSUE_SEEN,
    ISSUE_SEEN_LABELS,
    toLocalTime,
    toUtcTime,
    withIssueFilters,
} from '@/lib/issue-filters';

const ORDER_ERROR = 'To must be after From';

type RangeFieldProps = {
    id: string;
    label: 'From' | 'To';
    /** The time of the URL, in UTC. */
    value: string | null;
    /** The other end of the range, in UTC. */
    other: string | null;
    onCommit: (value: string | null) => void;
};

/**
 * One end of the range. Enter and leaving the field send it, and the field
 * keeps the focus after Enter. An end before the start is not sent.
 */
function RangeField({ id, label, value, other, onCommit }: RangeFieldProps) {
    const input = useRef<HTMLInputElement>(null);
    const ends = `${value ?? ''} ${other ?? ''}`;
    const [error, setError] = useState<string>();
    const [shown, setShown] = useState(ends);

    // New values of the URL end the error.
    if (ends !== shown) {
        setShown(ends);
        setError(undefined);
    }

    // A new value of the URL replaces the text. The input stays, so it
    // keeps the focus.
    useEffect(() => {
        if (input.current) {
            input.current.value = toLocalTime(value);
        }
    }, [value]);

    function commit(text: string): void {
        const next = toUtcTime(text);
        // A date with no time is the full day, as the server reads it.
        const limit =
            other?.length === 10
                ? `${other}T${label === 'To' ? '00:00' : '23:59'}`
                : other;
        const isWrong =
            next !== null &&
            limit !== null &&
            (label === 'To' ? next < limit : next > limit);

        setError(isWrong ? ORDER_ERROR : undefined);

        if (!isWrong && next !== value) {
            onCommit(next);
        }
    }

    return (
        <FieldShell id={id} label={label} error={error}>
            {(control) => (
                <Input
                    {...control}
                    ref={input}
                    type="datetime-local"
                    defaultValue={toLocalTime(value)}
                    className="md:w-52"
                    onBlur={(event) => commit(event.target.value)}
                    onKeyDown={(event) => {
                        if (event.key === 'Enter') {
                            event.preventDefault();
                            commit(event.currentTarget.value);
                        }
                    }}
                />
            )}
        </FieldShell>
    );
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
    const [wasRange, setWasRange] = useState(isRange);

    // "Clear the filters" and a removed chip also close the range.
    if (isRange !== wasRange) {
        setWasRange(isRange);

        if (!isRange) {
            setCustom(false);
        }
    }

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

    function commit(key: 'from' | 'to', value: string | null): void {
        onChange(withIssueFilters(filters, { [key]: value, seen: null }));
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
            {showRange && (
                <RangeField
                    id={fromId}
                    label="From"
                    value={filters.from}
                    other={filters.to}
                    onCommit={(value) => commit('from', value)}
                />
            )}
            {showRange && (
                <RangeField
                    id={toId}
                    label="To"
                    value={filters.to}
                    other={filters.from}
                    onCommit={(value) => commit('to', value)}
                />
            )}
        </>
    );
}
