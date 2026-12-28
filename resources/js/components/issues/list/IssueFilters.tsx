import { SlidersHorizontal } from 'lucide-react';
import type { ReactNode, RefObject } from 'react';

import { FilterChips } from '@/components/issues/list/FilterChips';
import { FilterControls } from '@/components/issues/list/FilterControls';
import { SearchInput } from '@/components/issues/list/SearchInput';
import { Button } from '@/components/ui/button';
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
import {
    activeFilterCount,
    applySearch,
    withIssueFilters,
} from '@/lib/issue-filters';
import type { FilterOptions } from '@/types/issues';
import type { Member } from '@/types/members';

type IssueFiltersProps = {
    filters: Filters;
    /** The sort, for the sheet on a phone. */
    sort: ReactNode;
    /** The deferred `filters_options` prop. Undefined until it loads. */
    options: FilterOptions | undefined;
    /** The deferred `members` prop: the assignee choices. */
    members: Member[] | undefined;
    /** The percent of the old events in the search, while a job adds them. */
    indexing?: number;
    /** The path that the search of the URL compares. */
    urlPath?: string;
    /** The shortcut `/` of the page gives this input the focus. */
    searchRef: RefObject<HTMLInputElement | null>;
    onChange: (next: Filters) => void;
    /** Opens the issue of a short id. The list stays when no issue has it. */
    onOpen: (next: Filters) => void;
    /** True while the list reloads. The old rows stay. */
    loading: boolean;
    /** False when the empty list already offers "Clear the filters". */
    showClear?: boolean;
};

/**
 * The search, the level, environment and release filters, and the chips of
 * the active filters. Below 768 px the filters and the sort move into a
 * sheet, and its button is next to the search. The URL owns every value, so
 * each change is a visit.
 */
export function IssueFilters({
    filters,
    sort,
    options,
    members,
    indexing,
    urlPath,
    searchRef: search,
    onChange,
    onOpen,
    loading,
    showClear = true,
}: IssueFiltersProps) {
    const isMobile = useIsMobile();
    const controls = (
        <FilterControls
            filters={filters}
            options={options}
            members={members}
            onChange={onChange}
        />
    );
    const activeCount = activeFilterCount(filters);

    return (
        <section aria-label="Filters" className="flex flex-col gap-3">
            {/* The search has a row of its own, so the placeholder that
                explains the culprit fits from 768 px. */}
            <div className="flex min-w-0 gap-2">
                <SearchInput
                    ref={search}
                    value={filters.query}
                    onSearch={(query) =>
                        onChange(withIssueFilters(filters, { query }))
                    }
                    onOpen={(query) =>
                        onOpen(withIssueFilters(filters, { query }))
                    }
                    onFilter={(parts) => {
                        const { next, rejected } = applySearch(filters, parts);

                        if (next !== null) {
                            onChange(next);
                        }

                        return rejected;
                    }}
                    applied={{ user: filters.user, url: filters.url }}
                    onSearchTitles={(guess) =>
                        onChange(
                            withIssueFilters(filters, {
                                [guess.filter]: null,
                                query: guess.text,
                            }),
                        )
                    }
                />
                {isMobile && (
                    <Sheet>
                        <SheetTrigger asChild>
                            <Button
                                variant="outline"
                                className="max-sm:px-3 pointer-coarse:h-11 pointer-coarse:min-w-11"
                            >
                                <SlidersHorizontal aria-hidden="true" />
                                <span className="max-sm:sr-only">
                                    Filters and sort
                                </span>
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
                                <SheetTitle>Filters and sort</SheetTitle>
                                <SheetDescription>
                                    The list changes when you pick a value.
                                </SheetDescription>
                            </SheetHeader>
                            <div className="flex flex-col gap-4 px-4">
                                {controls}
                                {sort}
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
            {/* The first option of each control names the filter ("All
                levels"), so the labels are for screen readers only. The
                sheet on a phone keeps the visible labels. */}
            {!isMobile && (
                <div className="flex flex-wrap items-end gap-3 [&_label]:sr-only">
                    {controls}
                </div>
            )}
            {indexing !== undefined && (
                <p className="text-sm text-muted-foreground">
                    Older errors are not in the search yet ({indexing}%).
                </p>
            )}
            <div className="flex min-w-0 flex-wrap items-start justify-between gap-x-4 gap-y-2">
                <FilterChips
                    filters={filters}
                    members={members}
                    onChange={onChange}
                    fallbackFocus={search}
                    showClear={showClear}
                    urlPath={urlPath}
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
