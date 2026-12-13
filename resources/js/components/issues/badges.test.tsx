import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { LevelBadge } from '@/components/issues/LevelBadge';
import { Sparkline } from '@/components/issues/Sparkline';
import { StatusBadge } from '@/components/issues/StatusBadge';

describe('LevelBadge', () => {
    it.each([
        ['fatal', 'destructive-solid'],
        ['error', 'destructive'],
        ['warning', 'warning'],
        ['info', 'info'],
        ['debug', 'secondary'],
    ])('shows the word and an icon for %s', (level, variant) => {
        render(<LevelBadge level={level} />);

        const badge = screen.getByText(level).closest('[data-slot="badge"]');
        expect(badge).toHaveAttribute('data-variant', variant);
        expect(badge).toHaveTextContent(`Level ${level}`);
        expect(badge?.querySelector('svg')).toHaveAttribute(
            'aria-hidden',
            'true',
        );
    });

    it('shows the Rollbar level critical as fatal', () => {
        render(<LevelBadge level="critical" />);

        expect(
            screen.getByText('critical').closest('[data-slot="badge"]'),
        ).toHaveAttribute('data-variant', 'destructive-solid');
    });

    it('shows an unknown level with the debug style and its own word', () => {
        render(<LevelBadge level="notice" />);

        expect(
            screen.getByText('notice').closest('[data-slot="badge"]'),
        ).toHaveAttribute('data-variant', 'secondary');
    });

    it('keeps the word for screen readers when compact', () => {
        render(<LevelBadge level="error" compact />);

        expect(screen.getByText('error')).toHaveClass('sr-only');
    });
});

describe('StatusBadge', () => {
    function badge(text: string | RegExp) {
        return screen.getByText(text).closest('[data-slot="badge"]');
    }

    it('shows an unresolved issue', () => {
        render(<StatusBadge status="unresolved" />);

        expect(badge('Unresolved')).toHaveAttribute('data-variant', 'outline');
        expect(badge('Unresolved')?.querySelector('svg')).not.toBeNull();
    });

    it('shows a resolved issue', () => {
        render(<StatusBadge status="resolved" />);

        expect(badge('Resolved')).toHaveAttribute('data-variant', 'success');
    });

    it('shows the release of an issue resolved in a release', () => {
        render(<StatusBadge status="resolved" resolvedInRelease="web@1.4.2" />);

        const release = screen.getByText('web@1.4.2');
        expect(release).toHaveAttribute('title', 'web@1.4.2');
        expect(release).toHaveClass('font-mono', 'truncate');
        expect(badge(/Resolved in/)).toHaveTextContent('Resolved in web@1.4.2');
    });

    it('shows a muted issue', () => {
        render(<StatusBadge status="muted" />);

        expect(badge('Muted')).toHaveAttribute('data-variant', 'secondary');
    });

    it('shows the end of a mute in UTC', () => {
        render(
            <StatusBadge status="muted" mutedUntil="2026-12-14T09:30:00Z" />,
        );

        const time = screen.getByText('2026-12-14 09:30:00 UTC');
        expect(time.tagName).toBe('TIME');
        expect(time).toHaveAttribute('datetime', '2026-12-14T09:30:00Z');
        expect(badge(/Muted until/)).toHaveTextContent(
            'Muted until 2026-12-14 09:30:00 UTC',
        );
    });

    it('marks a regressed issue with a word, not only a color', () => {
        render(<StatusBadge status="unresolved" regression />);

        expect(badge('Unresolved')).toBeInTheDocument();
        expect(badge('Regression')).toHaveAttribute(
            'data-variant',
            'destructive',
        );
    });

    it('shows no regression mark when the issue is not unresolved', () => {
        render(<StatusBadge status="resolved" regression />);

        expect(screen.queryByText('Regression')).not.toBeInTheDocument();
    });
});

describe('Sparkline', () => {
    it('names the total and the busiest hour', () => {
        render(<Sparkline values={[0, 2, 5, 0, 1]} />);

        const chart = screen.getByRole('img', {
            name: '8 events in the last 24 hours, at most 5 in one hour',
        });
        expect(chart.tagName.toLowerCase()).toBe('svg');
        expect(chart.querySelectorAll('rect')).toHaveLength(3);
    });

    it('uses the singular for one event', () => {
        render(<Sparkline values={[0, 1]} />);

        expect(
            screen.getByRole('img', {
                name: '1 event in the last 24 hours, at most 1 in one hour',
            }),
        ).toBeInTheDocument();
    });

    it('shows a flat line when there is no data', () => {
        render(<Sparkline values={[]} />);

        const chart = screen.getByRole('img', {
            name: 'No events in the last 24 hours',
        });
        expect(chart.querySelectorAll('rect')).toHaveLength(0);
        expect(chart.querySelectorAll('line')).toHaveLength(1);
    });

    it('takes extra classes, so a page can hide it on small screens', () => {
        render(<Sparkline values={[1]} className="hidden md:block" />);

        expect(screen.getByRole('img')).toHaveClass('hidden', 'md:block');
    });

    it('shows a flat line when every hour is zero', () => {
        render(<Sparkline values={Array.from({ length: 24 }, () => 0)} />);

        const chart = screen.getByRole('img', {
            name: 'No events in the last 24 hours',
        });
        expect(chart.querySelectorAll('rect')).toHaveLength(0);
    });
});
