import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

import { Time } from '@/components/common/Time';
import { formatTime } from '@/lib/format';

// The tests read the local time in one fixed zone: UTC-6, no daylight time.
beforeAll(() => {
    vi.stubEnv('TZ', 'America/Mexico_City');

    // Radix measures the tooltip. jsdom has no ResizeObserver.
    globalThis.ResizeObserver ??= class {
        observe() {}
        unobserve() {}
        disconnect() {}
    };
});

afterEach(() => {
    vi.useRealTimers();
});

const iso = '2026-12-12T09:30:00Z';
const now = Date.parse(iso);

describe('formatTime', () => {
    it('gives the local time with the zone name', () => {
        expect(formatTime(iso, 'local')).toBe('2026-12-12 03:30:00 CST');
    });

    it('gives the UTC time', () => {
        expect(formatTime(iso, 'utc')).toBe('2026-12-12 09:30:00 UTC');
        expect(formatTime('2026-12-12T09:30:00.123456Z', 'utc')).toBe(
            '2026-12-12 09:30:00 UTC',
        );
    });

    it('gives a short relative time', () => {
        expect(formatTime(iso, 'relative', now + 20_000)).toBe('just now');
        expect(formatTime(iso, 'relative', now - 20_000)).toBe('just now');
        expect(formatTime(iso, 'relative', now + 4 * 60_000)).toBe('4m ago');
        expect(formatTime(iso, 'relative', now + 3 * 3_600_000)).toBe('3h ago');
        expect(formatTime(iso, 'relative', now + 3 * 86_400_000)).toBe(
            '3d ago',
        );
        expect(formatTime(iso, 'relative', now - 2 * 3_600_000)).toBe('in 2h');
    });

    it('gives the local hour and day for a chart axis', () => {
        expect(formatTime(iso, 'hour')).toBe('03:30');
        expect(formatTime('2026-12-12T03:00:00Z', 'day')).toBe('Dec 11');
    });

    it('does not move a calendar date to another day', () => {
        expect(formatTime('2026-12-12', 'day')).toBe('Dec 12');
    });

    it('gives an empty string for a missing or bad value', () => {
        expect(formatTime(null, 'local')).toBe('');
        expect(formatTime(undefined, 'relative')).toBe('');
        expect(formatTime('not a date', 'utc')).toBe('');
    });
});

describe('Time', () => {
    it('renders a machine-readable time element with the relative text', () => {
        vi.useFakeTimers({ now: now + 4 * 60_000 });
        render(<Time value={iso} />);

        const time = screen.getByText('4m ago');
        expect(time.tagName).toBe('TIME');
        expect(time).toHaveAttribute('dateTime', '2026-12-12T09:30:00.000Z');
    });

    it('shows the local and the UTC time in a tooltip on focus', () => {
        vi.useFakeTimers({ now: now + 4 * 60_000 });
        render(<Time value={iso} />);

        const time = screen.getByText('4m ago');
        expect(time).toHaveAttribute('tabIndex', '0');
        act(() => {
            fireEvent.focus(time);
        });

        const tooltip = screen.getByRole('tooltip');
        expect(tooltip).toHaveTextContent('2026-12-12 03:30:00 CST');
        expect(tooltip).toHaveTextContent('2026-12-12 09:30:00 UTC');
        expect(time).toHaveAttribute('aria-describedby', tooltip.id);
    });

    it('shows the local time, and only the UTC time in the tooltip', () => {
        render(<Time value={iso} format="local" />);

        const time = screen.getByText('2026-12-12 03:30:00 CST');
        act(() => {
            fireEvent.focus(time);
        });

        const tooltip = screen.getByRole('tooltip');
        expect(tooltip).toHaveTextContent('2026-12-12 09:30:00 UTC');
        expect(tooltip).not.toHaveTextContent('CST');
    });

    it('shows the time with seconds, and the age and the zones in the tooltip', () => {
        vi.useFakeTimers({ now: now + 4 * 60_000 });
        render(<Time value={iso} format="exact" />);

        const time = screen.getByText('2026-12-12 03:30:00');
        act(() => {
            fireEvent.focus(time);
        });

        expect(screen.getByRole('tooltip')).toHaveTextContent(
            '4m ago2026-12-12 03:30:00 CST2026-12-12 09:30:00 UTC',
        );
    });

    it('updates the relative text on one shared timer', () => {
        vi.useFakeTimers({ now: now + 4 * 60_000 });
        const { unmount } = render(
            <ul>
                {Array.from({ length: 50 }, (_, index) => (
                    <li key={index}>
                        <Time value={iso} />
                    </li>
                ))}
            </ul>,
        );

        expect(screen.getAllByText('4m ago')).toHaveLength(50);
        expect(vi.getTimerCount()).toBe(1);

        act(() => {
            vi.advanceTimersByTime(60_000);
        });
        expect(screen.getAllByText('5m ago')).toHaveLength(50);

        unmount();
        expect(vi.getTimerCount()).toBe(0);
    });

    it('starts no timer for an absolute time', () => {
        vi.useFakeTimers({ now });
        render(<Time value={iso} format="local" />);

        expect(vi.getTimerCount()).toBe(0);
    });

    it('shows the fallback text for a missing time', () => {
        render(<Time value={null} />);

        const never = screen.getByText('Never');
        expect(never.tagName).not.toBe('TIME');
    });

    it('uses the fallback text from the props', () => {
        render(<Time value={null} fallback="Not resolved" />);

        expect(screen.getByText('Not resolved')).toBeInTheDocument();
    });
});
