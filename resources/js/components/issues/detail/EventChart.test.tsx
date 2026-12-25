import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { bucketLabel, EventChart } from '@/components/issues/detail/EventChart';
import { formatTime } from '@/lib/format';
import type { ChartPoint } from '@/types/issues';

const hours: ChartPoint[] = Array.from({ length: 24 }, (_, index) => ({
    time: new Date(Date.UTC(2026, 11, 12, 11 + index)).toISOString(),
    count: index === 23 ? 3 : 0,
}));

const days: ChartPoint[] = Array.from({ length: 14 }, (_, index) => ({
    time: new Date(Date.UTC(2026, 10, 30 + index)).toISOString().slice(0, 10),
    count: index === 13 ? 5 : 1,
}));

describe('EventChart', () => {
    it('labels the hour axis in local time', () => {
        render(<EventChart chart={{ hours, days }} />);

        const axis = screen.getByTestId('chart-axis');
        expect(axis).toHaveTextContent(formatTime(hours[0].time, 'hour'));
        expect(axis).toHaveTextContent(formatTime(hours[23].time, 'hour'));
        expect(bucketLabel(hours[0], 'hours')).toBe(
            new Intl.DateTimeFormat('en-US', {
                hour: '2-digit',
                minute: '2-digit',
                hourCycle: 'h23',
            }).format(new Date(hours[0].time)),
        );
    });

    it('has a text summary of both ranges', () => {
        render(<EventChart chart={{ hours, days }} />);

        expect(
            screen.getByText(
                '3 events in the last 24 hours. 18 events in the last 14 days.',
            ),
        ).toHaveClass('sr-only');
    });

    it('shows the total of the range next to the buttons', () => {
        render(<EventChart chart={{ hours, days }} />);

        expect(screen.getByText('3 events')).toBeInTheDocument();
        fireEvent.click(screen.getByRole('radio', { name: '14 days' }));
        expect(screen.getByText('18 events')).toBeInTheDocument();
        expect(screen.queryByText('3 events')).not.toBeInTheDocument();
    });

    it('has the color of the sparklines in both themes', () => {
        const { container } = render(<EventChart chart={{ hours, days }} />);

        expect(container.querySelectorAll('.bg-muted-foreground')).toHaveLength(
            1,
        );
        expect(container.querySelector('.bg-chart-1')).toBeNull();
    });

    it('switches to the days and labels them as calendar days', () => {
        render(<EventChart chart={{ hours, days }} />);

        fireEvent.click(screen.getByRole('radio', { name: '14 days' }));

        const axis = screen.getByTestId('chart-axis');
        expect(days[0].time).toBe('2026-11-30');
        expect(axis).toHaveTextContent('Nov 30');
        expect(axis).toHaveTextContent('Dec 13');
    });
});
