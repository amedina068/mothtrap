import { useState } from 'react';

import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { formatNumber, formatTime } from '@/lib/format';
import type { ChartPoint } from '@/types/issues';

export type IssueChart = { hours: ChartPoint[]; days: ChartPoint[] };

type Range = 'hours' | 'days';

function total(points: ChartPoint[]): number {
    return points.reduce((sum, point) => sum + point.count, 0);
}

function events(count: number): string {
    return `${formatNumber(count)} ${count === 1 ? 'event' : 'events'}`;
}

/** The axis label of a bucket, in the local zone, as the rest of the page. */
export function bucketLabel(point: ChartPoint, range: Range): string {
    return formatTime(point.time, range === 'hours' ? 'hour' : 'day');
}

/**
 * The events of the issue in the last 24 hours or the last 14 days. The
 * total of the range is next to the buttons. A screen reader gets a summary
 * of both ranges, because it cannot read the bars. The axis
 * and the bar titles use local time. The bars have the color of the
 * sparklines of the issue list, in both themes.
 */
export function EventChart({ chart }: { chart: IssueChart }) {
    const [range, setRange] = useState<Range>('hours');
    const points = range === 'hours' ? chart.hours : chart.days;
    const max = Math.max(1, ...points.map((point) => point.count));
    const ticks = [0, Math.floor((points.length - 1) / 2), points.length - 1];

    return (
        <div className="relative flex min-w-0 flex-col gap-3">
            <p className="sr-only">
                {events(total(chart.hours))} in the last 24 hours.{' '}
                {events(total(chart.days))} in the last 14 days.
            </p>
            <div className="flex flex-wrap items-center justify-between gap-2">
                <ToggleGroup
                    type="single"
                    size="sm"
                    variant="outline"
                    value={range}
                    aria-label="Chart range"
                    onValueChange={(value) => {
                        if (value === 'hours' || value === 'days') {
                            setRange(value);
                        }
                    }}
                >
                    <ToggleGroupItem value="hours">24 hours</ToggleGroupItem>
                    <ToggleGroupItem value="days">14 days</ToggleGroupItem>
                </ToggleGroup>
                <span aria-hidden className="text-sm text-body tabular-nums">
                    {events(total(points))}
                </span>
            </div>
            <div aria-hidden className="flex h-16 items-end gap-px">
                {points.map((point) => (
                    <div
                        key={point.time}
                        title={`${bucketLabel(point, range)}: ${events(point.count)}`}
                        className="flex h-full min-w-0 flex-1 items-end"
                    >
                        <div
                            className={
                                point.count > 0
                                    ? 'w-full rounded-t-sm bg-muted-foreground'
                                    : 'w-full rounded-t-sm bg-muted'
                            }
                            style={{
                                height: `${Math.max(4, (point.count / max) * 100)}%`,
                            }}
                        />
                    </div>
                ))}
            </div>
            <div
                data-testid="chart-axis"
                className="flex justify-between font-mono text-xs text-muted-foreground tabular-nums"
            >
                {points.length > 0 &&
                    ticks.map((index) => (
                        <span key={index}>
                            {bucketLabel(points[index], range)}
                        </span>
                    ))}
            </div>
        </div>
    );
}
