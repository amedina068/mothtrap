import { Link, usePage } from '@inertiajs/react';
import { useEffect, useSyncExternalStore } from 'react';

import AppLogo from '@/components/app/AppLogo';
import NavUser from '@/components/app/NavUser';
import ProjectSwitcher from '@/components/app/ProjectSwitcher';
import { useIconRail } from '@/components/app/use-icon-rail';
import {
    Sidebar,
    SidebarContent,
    SidebarFooter,
    SidebarGroup,
    SidebarGroupLabel,
    SidebarHeader,
    SidebarMenu,
    SidebarMenuButton,
    SidebarMenuItem,
    useSidebar,
} from '@/components/ui/sidebar';
import {
    isCurrent,
    organizationNav,
    pickProject,
    projectNav,
    readLastProject,
    rememberProject,
    subscribeLastProject,
} from '@/lib/nav';
import { index as projectsIndex } from '@/routes/projects';
import type { NavItem } from '@/types/navigation';

function NavGroup({ label, items }: { label: string; items: NavItem[] }) {
    const { url } = usePage();
    const { setOpenMobile } = useSidebar();
    const iconRail = useIconRail();

    return (
        <SidebarGroup>
            <SidebarGroupLabel className="truncate">{label}</SidebarGroupLabel>
            <SidebarMenu>
                {items.map((item) => {
                    const current = isCurrent(item, url);

                    return (
                        <SidebarMenuItem key={item.title}>
                            <SidebarMenuButton
                                asChild
                                isActive={current}
                                tooltip={iconRail ? item.title : undefined}
                                className="[&>svg]:text-muted-foreground data-[active=true]:[&>svg]:text-primary"
                            >
                                <Link
                                    href={item.href}
                                    aria-current={current ? 'page' : undefined}
                                    onClick={() => setOpenMobile(false)}
                                >
                                    <item.icon />
                                    <span>{item.title}</span>
                                </Link>
                            </SidebarMenuButton>
                        </SidebarMenuItem>
                    );
                })}
            </SidebarMenu>
        </SidebarGroup>
    );
}

/**
 * The app sidebar: the logo, the project switcher, the project and the
 * organization nav, and the user menu. Below 768 px it is a sheet.
 */
export default function AppSidebar() {
    const { props, url } = usePage();
    const { workspace } = props;
    const { setOpenMobile } = useSidebar();
    const lastProjectId = useSyncExternalStore(
        subscribeLastProject,
        readLastProject,
        () => null,
    );
    const project = pickProject(workspace, lastProjectId);
    const pageProjectId = workspace?.project?.id;

    // The project of a project page is also the last project, so the nav
    // keeps it on a page with no project. The switcher saves it the same way.
    useEffect(() => {
        if (pageProjectId) {
            rememberProject(pageProjectId);
        }
    }, [pageProjectId]);

    return (
        <Sidebar collapsible="icon" variant="inset">
            <nav aria-label="Main" className="flex min-h-0 flex-1 flex-col">
                <SidebarHeader>
                    <SidebarMenu>
                        <SidebarMenuItem>
                            <SidebarMenuButton size="lg" asChild>
                                <Link
                                    href={projectsIndex()}
                                    onClick={() => setOpenMobile(false)}
                                >
                                    <AppLogo />
                                </Link>
                            </SidebarMenuButton>
                        </SidebarMenuItem>
                    </SidebarMenu>
                    {workspace && (
                        <ProjectSwitcher
                            workspace={workspace}
                            current={project}
                            onPick={rememberProject}
                        />
                    )}
                </SidebarHeader>

                <SidebarContent>
                    {project && (
                        <NavGroup
                            label="Project"
                            items={projectNav(project, url)}
                        />
                    )}
                    <NavGroup
                        label={workspace?.organization.name ?? 'Organization'}
                        items={organizationNav}
                    />
                </SidebarContent>

                <SidebarFooter>
                    <NavUser />
                </SidebarFooter>
            </nav>
        </Sidebar>
    );
}
