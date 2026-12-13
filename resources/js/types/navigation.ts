import type { InertiaLinkProps } from '@inertiajs/react';
import type { LucideIcon } from 'lucide-react';

export type BreadcrumbItem = {
    title: string;
    href: NonNullable<InertiaLinkProps['href']>;
};

/**
 * One link of the sidebar. An `exact` item is current only on its own URL,
 * not on its child pages.
 */
export type NavItem = {
    title: string;
    href: string;
    icon: LucideIcon;
    exact?: boolean;
};
