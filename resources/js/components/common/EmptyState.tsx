import { Inbox, Lock, SearchX } from 'lucide-react';
import type { ReactNode } from 'react';

import { Button } from '@/components/ui/button';

type Common = { title: string; description?: string };

/**
 * The empty state of a page or a section. The page gives the copy.
 * "first-run" shows the action that fills the page, "no-results" offers to
 * clear the filters, and "permission" says who can do the action.
 */
export type EmptyStateProps = Common &
    (
        | { variant?: 'first-run'; action?: ReactNode }
        | {
              variant: 'no-results';
              onClearFilters: () => void;
              clearLabel?: string;
              /** More ways out, under the button. */
              action?: ReactNode;
          }
        | { variant: 'permission' }
    );

const icons = { 'first-run': Inbox, 'no-results': SearchX, permission: Lock };

export function EmptyState(props: EmptyStateProps) {
    const Icon = icons[props.variant ?? 'first-run'];

    return (
        <div className="flex flex-col items-center gap-2 rounded-xl bg-muted/60 px-6 py-10 text-center">
            <Icon aria-hidden className="size-5 text-muted-foreground" />
            <p className="font-medium text-foreground">{props.title}</p>
            {props.description && (
                <p className="max-w-md text-muted-foreground sm:text-sm">
                    {props.description}
                </p>
            )}
            {props.variant === 'no-results' && (
                <Button
                    variant="outline"
                    className="mt-2"
                    onClick={props.onClearFilters}
                >
                    {props.clearLabel ?? 'Clear the filters'}
                </Button>
            )}
            {'action' in props && props.action && (
                <div className="mt-2">{props.action}</div>
            )}
        </div>
    );
}
