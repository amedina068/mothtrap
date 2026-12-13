import { Link } from '@inertiajs/react';
import { Check, ChevronsUpDown, FolderGit2, Plus } from 'lucide-react';

import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
    SidebarMenu,
    SidebarMenuButton,
    SidebarMenuItem,
    useSidebar,
} from '@/components/ui/sidebar';
import type { WorkspaceProject } from '@/lib/nav';
import { create as projectsCreate } from '@/routes/projects';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { Workspace } from '@/types/projects';

type Props = {
    workspace: Workspace;
    current: WorkspaceProject | null;
    onPick: (id: number) => void;
};

export default function ProjectSwitcher({ workspace, current, onPick }: Props) {
    const { isMobile, state, setOpenMobile } = useSidebar();
    const canCreate = ['owner', 'admin'].includes(
        workspace.organization.role ?? '',
    );

    return (
        <SidebarMenu>
            <SidebarMenuItem>
                <DropdownMenu modal={false}>
                    <DropdownMenuTrigger asChild>
                        <SidebarMenuButton
                            tooltip={
                                !isMobile && state === 'collapsed'
                                    ? 'Switch the project'
                                    : undefined
                            }
                            className="data-[state=open]:bg-sidebar-accent data-[state=open]:text-sidebar-accent-foreground"
                        >
                            <FolderGit2 className="text-muted-foreground" />
                            <span className="min-w-0 flex-1 truncate font-medium">
                                {current ? (
                                    <>
                                        <span className="sr-only">
                                            Current project:{' '}
                                        </span>
                                        {current.name}
                                    </>
                                ) : (
                                    'Choose a project'
                                )}
                            </span>
                            <ChevronsUpDown className="ml-auto text-muted-foreground" />
                        </SidebarMenuButton>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent
                        className="w-(--radix-dropdown-menu-trigger-width) min-w-56"
                        side={
                            !isMobile && state === 'collapsed'
                                ? 'right'
                                : 'bottom'
                        }
                        align="start"
                    >
                        <DropdownMenuLabel className="truncate text-xs font-medium text-muted-foreground">
                            {workspace.organization.name}
                        </DropdownMenuLabel>
                        {workspace.projects.length === 0 && (
                            <p className="px-2 py-1.5 text-sm text-muted-foreground">
                                No projects yet.
                                {!canCreate &&
                                    ' Ask an admin to create a project.'}
                            </p>
                        )}
                        {workspace.projects.map((project) => (
                            <DropdownMenuItem key={project.id} asChild>
                                <Link
                                    href={issuesIndex(project.id)}
                                    aria-current={
                                        project.id === current?.id
                                            ? 'true'
                                            : undefined
                                    }
                                    onClick={() => {
                                        onPick(project.id);
                                        setOpenMobile(false);
                                    }}
                                >
                                    <span className="min-w-0 flex-1 truncate">
                                        {project.name}
                                    </span>
                                    {project.id === current?.id && (
                                        <Check className="text-primary" />
                                    )}
                                </Link>
                            </DropdownMenuItem>
                        ))}
                        {canCreate && (
                            <>
                                <DropdownMenuSeparator />
                                <DropdownMenuItem asChild>
                                    <Link
                                        href={projectsCreate()}
                                        onClick={() => setOpenMobile(false)}
                                    >
                                        <Plus />
                                        New project
                                    </Link>
                                </DropdownMenuItem>
                            </>
                        )}
                    </DropdownMenuContent>
                </DropdownMenu>
            </SidebarMenuItem>
        </SidebarMenu>
    );
}
