import { formatNumber } from '@/lib/format';
import { cn } from '@/lib/utils';

type SparklineProps = {
    /** The event counts of the last 24 hours, oldest hour first. */
    values: number[];
    width?: number;
    height?: number;
    className?: string;
};

function accessibleName(values: number[]): string {
    const total = values.reduce((sum, value) => sum + value, 0);

    if (total === 0) {
        return 'No events in the last 24 hours';
    }

    const events = total === 1 ? 'event' : 'events';

    return `${formatNumber(total)} ${events} in the last 24 hours, at most ${formatNumber(Math.max(...values))} in one hour`;
}

/** Hourly bars on a base line. With no events, only the base line shows. */
export function Sparkline({
    values,
    width = 96,
    height = 24,
    className,
}: SparklineProps) {
    const max = Math.max(1, ...values);
    const barWidth = width / Math.max(1, values.length);

    return (
        <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            role="img"
            aria-label={accessibleName(values)}
            className={cn('block shrink-0 overflow-visible', className)}
        >
            <line
                x1={0}
                x2={width}
                y1={height - 0.5}
                y2={height - 0.5}
                className="stroke-border"
                strokeWidth={1}
            />
            {values.map((value, index) => {
                if (value <= 0) {
                    return null;
                }

                const barHeight = Math.max(2, (value / max) * height);

                return (
                    <rect
                        key={index}
                        x={index * barWidth + 0.5}
                        width={Math.max(1, barWidth - 1)}
                        y={height - barHeight}
                        height={barHeight}
                        rx={0.5}
                        className="fill-muted-foreground"
                    />
                );
            })}
        </svg>
    );
}
