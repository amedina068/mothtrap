import { CircleAlert, CircleCheck, Info, TriangleAlert } from 'lucide-react';
import type { ReactNode } from 'react';

import { cn } from '@/lib/utils';

const variants = {
    info: { icon: Info, tone: 'bg-info/10 text-info' },
    success: { icon: CircleCheck, tone: 'bg-success/10 text-success' },
    warning: { icon: TriangleAlert, tone: 'bg-warning/10 text-warning' },
    destructive: {
        icon: CircleAlert,
        tone: 'bg-destructive/10 text-destructive',
    },
};

type BannerProps = {
    variant?: keyof typeof variants;
    /** What happened. */
    title: string;
    /** What to do, or a list of errors. */
    children?: ReactNode;
    action?: ReactNode;
    /**
     * Overrides the live region. A lasting condition that shows on page
     * load is a `status`, so it does not interrupt the screen reader.
     */
    role?: 'status' | 'alert';
};

/**
 * A condition of the whole page or the system. A warning or an error is an
 * alert. Other banners are a polite status.
 */
export function Banner({
    variant = 'info',
    title,
    children,
    action,
    role,
}: BannerProps) {
    const { icon: Icon, tone } = variants[variant];
    const urgent = variant === 'warning' || variant === 'destructive';

    return (
        <div
            role={role ?? (urgent ? 'alert' : 'status')}
            className={cn(
                'flex flex-col gap-3 rounded-xl px-4 py-3 sm:flex-row sm:items-start',
                tone,
            )}
        >
            <Icon aria-hidden className="mt-0.5 size-4 shrink-0" />
            <div className="flex min-w-0 flex-1 flex-col gap-1 sm:text-sm">
                <p className="font-medium wrap-anywhere">{title}</p>
                {children && <div className="text-foreground">{children}</div>}
            </div>
            {action}
        </div>
    );
}
