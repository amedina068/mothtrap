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
import type { BreadcrumbItem as Crumb } from '@/types/navigation';

function hrefOf(item: Crumb): string {
    return typeof item.href === 'string' ? item.href : item.href.url;
}

/**
 * The trail in the header. The last item is the current page. A long name
 * shortens with an ellipsis, so the header never scrolls sideways.
 */
export default function Breadcrumbs({ items }: { items: Crumb[] }) {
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
                        <BreadcrumbItem className="min-w-0">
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
                            <BreadcrumbSeparator className="shrink-0" />
                        )}
                    </Fragment>
                ))}
            </BreadcrumbList>
        </Breadcrumb>
    );
}
