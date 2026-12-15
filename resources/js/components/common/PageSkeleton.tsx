import { Skeleton } from '@/components/ui/skeleton';

type PageSkeletonProps = {
    /** "section" is for one deferred section, without a page heading. */
    variant?: 'list' | 'detail' | 'form' | 'section';
    rows?: number;
    label?: string;
};

export function PageSkeleton({
    variant = 'list',
    rows = 6,
    label = 'Loading',
}: PageSkeletonProps) {
    const lines = Array.from({ length: rows }, (_, index) => index);

    return (
        <div role="status" aria-busy="true" className="flex flex-col gap-8">
            <span className="sr-only">{label}</span>
            {variant !== 'section' && (
                <Skeleton aria-hidden className="h-7 w-48" />
            )}
            {variant === 'list' && (
                <div aria-hidden>
                    {lines.map((line) => (
                        <div
                            key={line}
                            className="flex h-12 items-center gap-4 border-b border-border"
                        >
                            <Skeleton className="h-4 flex-1" />
                            <Skeleton className="h-4 w-16" />
                            <Skeleton className="hidden h-4 w-20 sm:block" />
                        </div>
                    ))}
                </div>
            )}
            {variant === 'detail' && (
                <div aria-hidden className="flex flex-col gap-4">
                    <div className="flex gap-2">
                        <Skeleton className="h-6 w-16" />
                        <Skeleton className="h-6 w-20" />
                    </div>
                    <Skeleton className="h-64 w-full rounded-xl" />
                </div>
            )}
            {variant === 'form' && (
                <div aria-hidden className="flex max-w-2xl flex-col gap-6">
                    {lines.slice(0, 3).map((line) => (
                        <div key={line} className="flex flex-col gap-2">
                            <Skeleton className="h-4 w-24" />
                            <Skeleton className="h-10 w-full" />
                        </div>
                    ))}
                </div>
            )}
            {variant === 'section' && (
                <div aria-hidden className="flex flex-col gap-3">
                    {lines.slice(0, 3).map((line) => (
                        <Skeleton key={line} className="h-4 w-full" />
                    ))}
                </div>
            )}
        </div>
    );
}
