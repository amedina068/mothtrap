import type { ReactNode } from 'react';

import { Time } from '@/components/common/Time';
import {
    Table,
    TableBody,
    TableCaption,
    TableCell,
    TableHead,
    TableHeader,
    TableRow,
} from '@/components/ui/table';
import { formatBytes, formatNumber } from '@/lib/format';
import { cn } from '@/lib/utils';

/** One uploaded source map. The content never leaves the server. */
export type SourceMapRow = {
    id: number;
    name: string;
    source_file: string;
    debug_id: string | null;
    size: number;
    created_at: string | null;
    updated_at: string | null;
    last_used_at: string | null;
};

/** The maps that the page shows, with the count and the total size of all the maps. */
export type SourceMaps = {
    data: SourceMapRow[];
    total: number;
    total_size: number;
};

// Below 640 px the debug ID column does not show.
const WIDE = 'hidden sm:table-cell';

/** The h2 of a section with source maps, with the count and the size. */
export function SourceMapHeading({
    id,
    sourceMaps,
    children,
}: {
    id: string;
    sourceMaps: SourceMaps;
    children: ReactNode;
}) {
    return (
        <div className="flex flex-wrap items-baseline justify-between gap-2">
            <h2 id={id} className="text-base font-semibold text-foreground">
                {children}
            </h2>
            {sourceMaps.total > 0 && (
                <p className="text-sm text-muted-foreground">
                    {formatNumber(sourceMaps.total)}{' '}
                    {sourceMaps.total === 1 ? 'file' : 'files'},{' '}
                    {formatBytes(sourceMaps.total_size)}
                </p>
            )}
        </div>
    );
}

export function SourceMapTable({
    maps,
    caption,
}: {
    maps: SourceMapRow[];
    /** What the rows are, for a screen reader. */
    caption: string;
}) {
    return (
        <Table className="table-fixed">
            <TableCaption className="sr-only">{caption}</TableCaption>
            <TableHeader>
                <TableRow>
                    <TableHead>Name</TableHead>
                    <TableHead className="w-20 sm:w-24">Size</TableHead>
                    <TableHead className={cn(WIDE, 'w-1/4')}>
                        Debug ID
                    </TableHead>
                    <TableHead className="w-28 sm:w-36">Last build</TableHead>
                </TableRow>
            </TableHeader>
            <TableBody>
                {maps.map((map) => (
                    <TableRow key={map.id}>
                        <TableCell className="font-mono text-xs break-all whitespace-normal text-foreground">
                            {map.name}
                        </TableCell>
                        <TableCell className="text-xs">
                            {formatBytes(map.size)}
                        </TableCell>
                        <TableCell
                            className={cn(
                                WIDE,
                                'font-mono text-xs break-all whitespace-normal',
                            )}
                        >
                            {map.debug_id ?? (
                                <span className="font-sans text-muted-foreground">
                                    None
                                </span>
                            )}
                        </TableCell>
                        <TableCell>
                            <Time
                                value={map.updated_at ?? map.created_at}
                                className="text-xs"
                            />
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}
