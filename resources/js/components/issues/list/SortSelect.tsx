import { useId } from 'react';

import {
    NativeSelect,
    NativeSelectOption,
} from '@/components/ui/native-select';
import type { IssueSort } from '@/lib/issue-filters';
import { ISSUE_SORT_LABELS, ISSUE_SORTS } from '@/lib/issue-filters';
import { cn } from '@/lib/utils';

type SortSelectProps = {
    value: IssueSort;
    onChange: (sort: IssueSort) => void;
    /** The label is above the select, as in the sheet of the filters. */
    stacked?: boolean;
};

/** The sort of the issue list. Each sort puts the largest value first. */
export function SortSelect({
    value,
    onChange,
    stacked = false,
}: SortSelectProps) {
    const id = useId();

    return (
        <div
            className={cn(
                'flex shrink-0 gap-2',
                stacked ? 'flex-col' : 'items-center',
            )}
        >
            <label
                htmlFor={id}
                className={cn(
                    'text-sm font-medium whitespace-nowrap',
                    !stacked && 'text-muted-foreground',
                )}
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
                        {ISSUE_SORT_LABELS[sort]}
                    </NativeSelectOption>
                ))}
            </NativeSelect>
        </div>
    );
}
