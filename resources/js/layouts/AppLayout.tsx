import { usePage } from '@inertiajs/react';
import { useEffect, useRef, type ReactNode } from 'react';

import AppSidebar from '@/components/app/AppSidebar';
import {
    SidebarProvider,
    SidebarTrigger,
    useSidebar,
} from '@/components/ui/sidebar';

/**
 * Opens the sheet below 768 px. From 768 px it collapses the sidebar to
 * its icons.
 */
function SidebarToggle() {
    const { isMobile, open, openMobile } = useSidebar();
    const trigger = useRef<HTMLButtonElement>(null);
    const wasOpen = useRef(false);

    // The sheet has no Radix trigger, so Radix cannot give the focus back
    // when the sheet closes. Give it back to this button.
    useEffect(() => {
        if (wasOpen.current && !openMobile) {
            trigger.current?.focus();
        }

        wasOpen.current = openMobile;
    }, [openMobile]);

    return (
        <SidebarTrigger
            ref={trigger}
            aria-label="Menu"
            aria-expanded={isMobile ? openMobile : open}
            className="-ml-2 size-10 text-muted-foreground hover:text-foreground"
        />
    );
}

/**
 * The shell of the signed-in pages: the sidebar, a header and the main
 * content. B1f adds the breadcrumbs and the skip link to the header.
 */
export default function AppLayout({ children }: { children: ReactNode }) {
    const { sidebarOpen } = usePage().props;

    return (
        <SidebarProvider defaultOpen={sidebarOpen}>
            <AppSidebar />
            <div className="relative flex min-w-0 flex-1 flex-col bg-background md:peer-data-[variant=inset]:m-2 md:peer-data-[variant=inset]:ml-0 md:peer-data-[variant=inset]:rounded-xl md:peer-data-[variant=inset]:shadow-sm md:peer-data-[variant=inset]:ring-1 md:peer-data-[variant=inset]:ring-edge md:peer-data-[variant=inset]:peer-data-[state=collapsed]:ml-2">
                <header className="flex h-14 shrink-0 items-center gap-2 px-4 sm:px-6 lg:px-8">
                    <SidebarToggle />
                </header>
                <main className="w-full flex-1 px-4 pt-2 pb-8 sm:px-6 lg:px-8">
                    {children}
                </main>
            </div>
        </SidebarProvider>
    );
}
