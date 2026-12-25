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
 * text summary above the bars is the text version of the chart. The axis
 * and the bar titles use local time. The bars have the color of the
 * sparklines of the issue list, in both themes.
 */
export function EventChart({ chart }: { chart: IssueChart }) {
    const [range, setRange] = useState<Range>('hours');
    const points = range === 'hours' ? chart.hours : chart.days;
    const max = Math.max(1, ...points.map((point) => point.count));
    const ticks = [0, Math.floor((points.length - 1) / 2), points.length - 1];

    return (
        <div className="flex min-w-0 flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-body sm:text-sm">
                    {events(total(chart.hours))} in the last 24 hours.{' '}
                    {events(total(chart.days))} in the last 14 days.
                </p>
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
