import { useEffect, useRef, type ReactNode } from 'react';

import Breadcrumbs from '@/components/app/Breadcrumbs';
import { SidebarTrigger, useSidebar } from '@/components/ui/sidebar';
import type { BreadcrumbItem } from '@/types/navigation';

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
            className="-ml-2 size-10 shrink-0 text-muted-foreground hover:text-foreground"
        />
    );
}

/** The header of the shell: the sidebar toggle, the breadcrumbs and the page controls. */
export default function AppHeader({
    breadcrumbs,
    actions,
}: {
    breadcrumbs: BreadcrumbItem[];
    /** Small controls at the end, for example "Next issue". */
    actions?: ReactNode;
}) {
    return (
        <header className="flex h-14 shrink-0 items-center gap-2 px-4 sm:px-6 lg:px-8">
            <SidebarToggle />
            <Breadcrumbs items={breadcrumbs} compact={Boolean(actions)} />
            {actions && <div className="ml-auto shrink-0">{actions}</div>}
        </header>
    );
}
