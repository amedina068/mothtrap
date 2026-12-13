import { useId } from 'react';

import {
    NativeSelect,
    NativeSelectOption,
} from '@/components/ui/native-select';
import type { IssueSort } from '@/lib/issue-filters';
import { ISSUE_SORTS } from '@/lib/issue-filters';

const LABELS: Record<IssueSort, string> = {
    last_seen: 'Last seen',
    first_seen: 'First seen',
    events: 'Events',
    users: 'Users',
};

type SortSelectProps = {
    value: IssueSort;
    onChange: (sort: IssueSort) => void;
};

/** The sort of the issue list. Each sort puts the largest value first. */
export function SortSelect({ value, onChange }: SortSelectProps) {
    const id = useId();

    return (
        <div className="flex shrink-0 items-center gap-2">
            <label
                htmlFor={id}
                className="text-sm font-medium whitespace-nowrap text-muted-foreground"
            >
                Sort by
            </label>
            <NativeSelect
                id={id}
                value={value}
                onChange={(event) => {
                    const sort = ISSUE_SORTS.find(
                        (item) => item === event.target.value,
                    );

                    if (sort) {
                        onChange(sort);
                    }
                }}
            >
                {ISSUE_SORTS.map((sort) => (
                    <NativeSelectOption key={sort} value={sort}>
                        {LABELS[sort]}
                    </NativeSelectOption>
                ))}
            </NativeSelect>
        </div>
    );
}
