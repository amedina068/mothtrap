import { CircleAlert } from 'lucide-react';

import { Button } from '@/components/ui/button';

type ErrorStateProps = {
    /** What happened, for example "The issues did not load." */
    title: string;
    /** What to do next. */
    description?: string;
    onRetry: () => void;
    retrying?: boolean;
    retryLabel?: string;
};

export function ErrorState({
    title,
    description,
    onRetry,
    retrying = false,
    retryLabel = 'Try again',
}: ErrorStateProps) {
    return (
        <div
            role="alert"
            className="flex flex-col items-center gap-2 rounded-xl bg-destructive/10 px-6 py-10 text-center"
        >
            <CircleAlert aria-hidden className="size-5 text-destructive" />
            <p className="font-medium text-destructive">{title}</p>
            {description && (
                <p className="max-w-md text-foreground sm:text-sm">
                    {description}
                </p>
            )}
            <Button
                variant="outline"
                className="mt-2"
                loading={retrying}
                onClick={onRetry}
            >
                {retryLabel}
            </Button>
        </div>
    );
}
