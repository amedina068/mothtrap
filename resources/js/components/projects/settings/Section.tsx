import type { ReactNode } from 'react';

type SectionProps = {
    /** The id of the h2. The section uses it as its name. */
    id: string;
    title: string;
    description?: ReactNode;
    children: ReactNode;
};

/** One section of the project settings: an h2, a description and content. */
export function Section({ id, title, description, children }: SectionProps) {
    return (
        <section aria-labelledby={id} className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
                <h2 id={id} className="text-base font-semibold">
                    {title}
                </h2>
                {description && (
                    <p className="text-muted-foreground sm:text-sm">
                        {description}
                    </p>
                )}
            </div>
            {children}
        </section>
    );
}
