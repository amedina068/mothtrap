import { Link, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import AppLogo from '@/components/app/AppLogo';
import NavUser from '@/components/app/NavUser';
import ProjectSwitcher from '@/components/app/ProjectSwitcher';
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
} from '@/lib/nav';
import { index as projectsIndex } from '@/routes/projects';
import type { NavItem } from '@/types/navigation';
import type { Workspace } from '@/types/projects';

function NavGroup({ label, items }: { label: string; items: NavItem[] }) {
    const { url } = usePage();
    const { isMobile, state, setOpenMobile } = useSidebar();
    // A hidden tooltip still takes the first Escape, so add it only when
    // the labels are hidden.
    const showTooltip = !isMobile && state === 'collapsed';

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
                                tooltip={showTooltip ? item.title : undefined}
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
    const workspace = usePage().props.workspace as Workspace | null;
    const { setOpenMobile } = useSidebar();
    const [lastProjectId, setLastProjectId] = useState(readLastProject);
    const project = pickProject(workspace, lastProjectId);
    const pageProjectId = workspace?.project?.id;

    useEffect(() => {
        if (pageProjectId) {
            rememberProject(pageProjectId);
        }
    }, [pageProjectId]);

    const pick = (id: number) => {
        rememberProject(id);
        setLastProjectId(id);
    };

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
                            onPick={pick}
                        />
                    )}
                </SidebarHeader>

                <SidebarContent>
                    {project && (
                        <NavGroup
                            label="Project"
                            items={projectNav(project.id)}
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
