import type { LucideIcon } from 'lucide-react';
import { Bug, CircleX, Info, OctagonX, TriangleAlert } from 'lucide-react';

import { Badge } from '@/components/ui/badge';
import { cn } from '@/lib/utils';
import type { Level } from '@/types/issues';

type BadgeVariant =
    'destructive-solid' | 'destructive' | 'warning' | 'info' | 'secondary';

const LEVEL_STYLES: Record<Level, { variant: BadgeVariant; icon: LucideIcon }> =
    {
        fatal: { variant: 'destructive-solid', icon: OctagonX },
        error: { variant: 'destructive', icon: CircleX },
        warning: { variant: 'warning', icon: TriangleAlert },
        info: { variant: 'info', icon: Info },
        debug: { variant: 'secondary', icon: Bug },
    };

function levelStyle(level: string) {
    // Rollbar sends `critical` for the Sentry level `fatal`.
    const known = level === 'critical' ? 'fatal' : level;

    return LEVEL_STYLES[known as Level] ?? LEVEL_STYLES.debug;
}

type LevelBadgeProps = {
    level: Level | string;
    /** Below 640 px, show only the icon. Screen readers still read the word. */
    compact?: boolean;
};

export function LevelBadge({ level, compact = false }: LevelBadgeProps) {
    const { variant, icon: Icon } = levelStyle(level);

    return (
        <Badge variant={variant} className="font-mono">
            <Icon aria-hidden="true" />
            <span className="sr-only">Level </span>
            <span className={cn(compact && 'sr-only sm:not-sr-only')}>
                {level}
            </span>
        </Badge>
    );
}
