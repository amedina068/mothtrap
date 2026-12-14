import { Deferred, router } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { Component, useId } from 'react';

import { ErrorState } from '@/components/common/ErrorState';
import { PageSkeleton } from '@/components/common/PageSkeleton';

type BoundaryProps = {
    errorTitle: string;
    onRetry: () => void;
    children: ReactNode;
};

/**
 * Catches a render error of one section, so bad event data breaks only
 * that section. "Try again" renders the section again.
 */
class SectionBoundary extends Component<BoundaryProps, { failed: boolean }> {
    state = { failed: false };

    static getDerivedStateFromError(): { failed: boolean } {
        return { failed: true };
    }

    render() {
        if (!this.state.failed) {
            return this.props.children;
        }

        return (
            <ErrorState
                title={this.props.errorTitle}
                description="The rest of the page works. Try again to show this section."
                onRetry={() => {
                    this.setState({ failed: false });
                    this.props.onRetry();
                }}
            />
        );
    }
}

type DeferredSectionProps = {
    title: string;
    /** What failed, for example "The event chart did not load." */
    errorTitle: string;
    /**
     * The deferred props of the section. The section shows a skeleton until
     * they load, and an error with "Try again" when the server rescued one.
     * With no `data`, the section only catches its render errors.
     */
    data?: string[];
    /** Buttons for the section heading, for example a copy button. */
    actions?: ReactNode;
    children: () => ReactNode;
};

/** One section of the issue page, with its h2, its loading and its error. */
export function DeferredSection({
    title,
    errorTitle,
    data,
    actions,
    children,
}: DeferredSectionProps) {
    const headingId = useId();
    const reload = () => {
        if (data) {
            router.reload({ only: data });
        }
    };

    return (
        <section
            aria-labelledby={headingId}
            className="flex min-w-0 flex-col gap-4 rounded-xl bg-card p-4 shadow-sm ring-1 ring-edge sm:p-5"
        >
            <div className="flex items-center justify-between gap-2">
                <h2
                    id={headingId}
                    className="text-base font-semibold text-foreground"
                >
                    {title}
                </h2>
                {actions}
            </div>
            <SectionBoundary errorTitle={errorTitle} onRetry={reload}>
                {data ? (
                    <Deferred
                        data={data}
                        fallback={
                            <PageSkeleton
                                variant="section"
                                label={`Loading ${title.toLowerCase()}`}
                            />
                        }
                        rescue={({ reloading }) => (
                            <ErrorState
                                title={errorTitle}
                                description="The rest of the page works. Try again to load this section."
                                onRetry={reload}
                                retrying={reloading}
                            />
                        )}
                    >
                        {children}
                    </Deferred>
                ) : (
                    children()
                )}
            </SectionBoundary>
        </section>
    );
}
