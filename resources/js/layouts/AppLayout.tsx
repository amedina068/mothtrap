import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import AppHeader from '@/components/app/AppHeader';
import AppSidebar from '@/components/app/AppSidebar';
import SkipLink from '@/components/app/SkipLink';
import { SidebarProvider } from '@/components/ui/sidebar';
import { useFocusMain } from '@/hooks/use-focus-main';
import { MAIN_ID } from '@/lib/nav';
import type { BreadcrumbItem } from '@/types/navigation';

/**
 * The shell of the signed-in pages: the skip link, the sidebar, the header
 * with the breadcrumbs and the main content. The main element is the one
 * content container. Its padding sets the left edge of every page, so a
 * page adds no side padding and does not center itself.
 */
export default function AppLayout({
    breadcrumbs = [],
    headerActions,
    children,
}: {
    breadcrumbs?: BreadcrumbItem[];
    /** Small controls at the end of the header, for example "Next issue". */
    headerActions?: ReactNode;
    children: ReactNode;
}) {
    const { sidebarOpen } = usePage().props;
    useFocusMain();

    return (
        <SidebarProvider defaultOpen={sidebarOpen}>
            <SkipLink />
            <AppSidebar />
            <div className="relative flex min-w-0 flex-1 flex-col bg-background md:peer-data-[variant=inset]:m-2 md:peer-data-[variant=inset]:ml-0 md:peer-data-[variant=inset]:rounded-xl md:peer-data-[variant=inset]:shadow-sm md:peer-data-[variant=inset]:ring-1 md:peer-data-[variant=inset]:ring-edge md:peer-data-[variant=inset]:peer-data-[state=collapsed]:ml-2">
                <AppHeader breadcrumbs={breadcrumbs} actions={headerActions} />
                <main
                    id={MAIN_ID}
                    tabIndex={-1}
                    className="w-full flex-1 px-4 pt-2 pb-8 outline-none sm:px-6 lg:px-8 [&_h1]:outline-none"
                >
                    {children}
                </main>
            </div>
        </SidebarProvider>
    );
}
