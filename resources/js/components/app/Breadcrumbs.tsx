import { Link } from '@inertiajs/react';
import { Fragment } from 'react';

import {
    Breadcrumb,
    BreadcrumbItem,
    BreadcrumbLink,
    BreadcrumbList,
    BreadcrumbPage,
    BreadcrumbSeparator,
} from '@/components/ui/breadcrumb';
import { cn } from '@/lib/utils';
import type { BreadcrumbItem as Crumb } from '@/types/navigation';

function hrefOf(item: Crumb): string {
    return typeof item.href === 'string' ? item.href : item.href.url;
}

/**
 * The trail in the header. The last item is the current page. A long name
 * shortens with an ellipsis, so the header never scrolls sideways. With
 * `compact`, a phone shows only the current page, because the controls of
 * the header need the room.
 */
export default function Breadcrumbs({
    items,
    compact = false,
}: {
    items: Crumb[];
    compact?: boolean;
}) {
    if (items.length === 0) {
        return null;
    }

    return (
        <Breadcrumb aria-label="Breadcrumb" className="min-w-0">
            <BreadcrumbList className="flex-nowrap">
                {items.map((item, index) => (
                    // On the first account page, "Account" and the page
                    // share one href, so the key also has the title.
                    <Fragment key={`${item.title} ${hrefOf(item)}`}>
                        <BreadcrumbItem
                            className={cn(
                                'min-w-0',
                                compact &&
                                    index < items.length - 1 &&
                                    'max-sm:hidden',
                            )}
                        >
                            {index === items.length - 1 ? (
                                <BreadcrumbPage className="truncate font-medium">
                                    {item.title}
                                </BreadcrumbPage>
                            ) : (
                                <BreadcrumbLink
                                    asChild
                                    className="truncate rounded-sm py-2.5 focus-ring outline-none"
                                >
                                    <Link href={item.href}>{item.title}</Link>
                                </BreadcrumbLink>
                            )}
                        </BreadcrumbItem>
                        {index < items.length - 1 && (
                            <BreadcrumbSeparator
                                className={cn(
                                    'shrink-0',
                                    compact && 'max-sm:hidden',
                                )}
                            />
                        )}
                    </Fragment>
                ))}
            </BreadcrumbList>
        </Breadcrumb>
    );
}
