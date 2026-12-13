import { Deferred, router } from '@inertiajs/react';
import { SlidersHorizontal } from 'lucide-react';
import { useId, useRef } from 'react';

import { FilterChips } from '@/components/issues/list/FilterChips';
import { ReleaseCombobox } from '@/components/issues/list/ReleaseCombobox';
import { SearchInput } from '@/components/issues/list/SearchInput';
import { Button } from '@/components/ui/button';
import {
    NativeSelect,
    NativeSelectOption,
} from '@/components/ui/native-select';
import {
    Sheet,
    SheetClose,
    SheetContent,
    SheetDescription,
    SheetFooter,
    SheetHeader,
    SheetTitle,
    SheetTrigger,
} from '@/components/ui/sheet';
import { Spinner } from '@/components/ui/spinner';
import { useIsMobile } from '@/hooks/use-mobile';
import type { IssueFilters as Filters } from '@/lib/issue-filters';
import { withIssueFilters } from '@/lib/issue-filters';
import type { FilterOptions, Level } from '@/types/issues';

const LEVELS: { value: Level; label: string }[] = [
    { value: 'fatal', label: 'Fatal' },
    { value: 'error', label: 'Error' },
    { value: 'warning', label: 'Warning' },
    { value: 'info', label: 'Info' },
    { value: 'debug', label: 'Debug' },
];

type IssueFiltersProps = {
    filters: Filters;
    /** The deferred `filters_options` prop. Undefined until it loads. */
    options: FilterOptions | undefined;
    onChange: (next: Filters) => void;
    /** True while the list reloads. The old rows stay. */
    loading: boolean;
    /** False when the empty list already offers "Clear the filters". */
    showClear?: boolean;
};

/**
 * The search, the level, environment and release filters, and the chips of
 * the active filters. Below 768 px the three filters move into a sheet. The
 * URL owns every value, so each change is a visit.
 */
export function IssueFilters({
    filters,
    options,
    onChange,
    loading,
    showClear = true,
}: IssueFiltersProps) {
    const isMobile = useIsMobile();
    const search = useRef<HTMLInputElement>(null);
    const controls = (
        <Deferred
            data="filters_options"
            fallback={
                <FilterControls
                    filters={filters}
                    options={undefined}
                    unavailableText="Loading"
                    onChange={onChange}
                />
            }
            rescue={({ reloading }) => (
                <>
                    <FilterControls
                        filters={filters}
                        options={undefined}
                        unavailableText="Not loaded"
                        onChange={onChange}
                    />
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
            <FilterControls
                filters={filters}
                options={options}
                unavailableText="Loading"
                onChange={onChange}
            />
        </Deferred>
    );
    const activeCount =
        [filters.level, filters.environment, filters.release].filter(
            (value) => value !== null,
        ).length + filters.tags.length;

    return (
        <section aria-label="Filters" className="flex flex-col gap-3">
            {/* The search has a row of its own, so the placeholder that
                explains the culprit fits from 768 px. */}
            <div className="flex min-w-0 flex-col gap-2 sm:flex-row">
                <SearchInput
                    ref={search}
                    value={filters.query}
                    onSearch={(query) =>
                        onChange(withIssueFilters(filters, { query }))
                    }
                />
                {isMobile && (
                    <Sheet>
                        <SheetTrigger asChild>
                            <Button variant="outline" className="self-start">
                                <SlidersHorizontal aria-hidden="true" />
                                Filters
                                {activeCount > 0 && (
                                    <span className="rounded-full bg-primary px-1.5 text-xs text-primary-foreground tabular-nums">
                                        {activeCount}
                                        <span className="sr-only">
                                            {' active'}
                                        </span>
                                    </span>
                                )}
                            </Button>
                        </SheetTrigger>
                        <SheetContent side="bottom" className="gap-0">
                            <SheetHeader>
                                <SheetTitle>Filters</SheetTitle>
                                <SheetDescription>
                                    The list changes when you pick a value.
                                </SheetDescription>
                            </SheetHeader>
                            <div className="flex flex-col gap-4 px-4">
                                {controls}
                            </div>
                            <SheetFooter>
                                <SheetClose asChild>
                                    <Button>Show the issues</Button>
                                </SheetClose>
                            </SheetFooter>
                        </SheetContent>
                    </Sheet>
                )}
            </div>
            {!isMobile && (
                <div className="flex flex-wrap items-end gap-3">{controls}</div>
            )}
            <div className="flex min-w-0 flex-wrap items-start justify-between gap-x-4 gap-y-2">
                <FilterChips
                    filters={filters}
                    onChange={onChange}
                    fallbackFocus={search}
                    showClear={showClear}
                />
                <p
                    role="status"
                    className="ml-auto flex min-h-8 items-center gap-2 text-sm text-muted-foreground empty:min-h-0"
                >
                    {loading && (
                        <>
                            <Spinner aria-hidden="true" role={undefined} />
                            Loading the issues
                        </>
                    )}
                </p>
            </div>
        </section>
    );
}

type FilterControlsProps = {
    filters: Filters;
    options: FilterOptions | undefined;
    /** The first choice of a select while `options` is undefined. */
    unavailableText: string;
    onChange: (next: Filters) => void;
};

function FilterControls({
    filters,
    options,
    unavailableText,
    onChange,
}: FilterControlsProps) {
    const levelId = useId();
    const environmentId = useId();
    const environments = withActive(options?.environments, filters.environment);

    return (
        <>
            <div className="flex min-w-0 flex-col gap-1.5">
                <label htmlFor={levelId} className="text-sm font-medium">
                    Level
                </label>
                <NativeSelect
                    id={levelId}
                    value={filters.level ?? ''}
                    className="md:w-36"
                    onChange={(event) =>
                        onChange(
                            withIssueFilters(filters, {
                                level:
                                    LEVELS.find(
                                        (level) =>
                                            level.value === event.target.value,
                                    )?.value ?? null,
                            }),
                        )
                    }
                >
                    <NativeSelectOption value="">All levels</NativeSelectOption>
                    {LEVELS.map((level) => (
                        <NativeSelectOption
                            key={level.value}
                            value={level.value}
                        >
                            {level.label}
                        </NativeSelectOption>
                    ))}
                </NativeSelect>
            </div>
            <div className="flex min-w-0 flex-col gap-1.5">
                <label htmlFor={environmentId} className="text-sm font-medium">
                    Environment
                </label>
                <NativeSelect
                    id={environmentId}
                    value={filters.environment ?? ''}
                    disabled={environments === undefined}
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
                        {environments === undefined
                            ? unavailableText
                            : 'All environments'}
                    </NativeSelectOption>
                    {(
                        environments ??
                        (filters.environment === null
                            ? []
                            : [filters.environment])
                    ).map((environment) => (
                        <NativeSelectOption
                            key={environment}
                            value={environment}
                        >
                            {environment}
                        </NativeSelectOption>
                    ))}
                </NativeSelect>
            </div>
            <ReleaseCombobox
                value={filters.release}
                releases={options?.releases}
                unavailableText={unavailableText}
                onChange={(release) =>
                    onChange(withIssueFilters(filters, { release }))
                }
            />
        </>
    );
}

/** The choices with the active value, also when the server left it out. */
function withActive(
    values: string[] | undefined,
    active: string | null,
): string[] | undefined {
    if (values === undefined || active === null || values.includes(active)) {
        return values;
    }

    return [...values, active];
}
