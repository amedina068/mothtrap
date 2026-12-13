import { Link, router, usePage } from '@inertiajs/react';
import { ChevronsUpDown, LogOut, SunMoon, UserRound } from 'lucide-react';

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
import { initials } from '@/lib/nav';
import { logout } from '@/routes';
import { edit as appearanceEdit } from '@/routes/appearance';
import { edit as profileEdit } from '@/routes/profile';

/** The user menu at the foot of the sidebar. It reads `name` and `email`. */
export default function NavUser() {
    const { name, email } = usePage().props.auth.user;
    const { isMobile, state, setOpenMobile } = useSidebar();
    const closeSheet = () => setOpenMobile(false);

    return (
        <SidebarMenu>
            <SidebarMenuItem>
                <DropdownMenu modal={false}>
                    <DropdownMenuTrigger asChild>
                        <SidebarMenuButton
                            size="lg"
                            className="data-[state=open]:bg-sidebar-accent data-[state=open]:text-sidebar-accent-foreground"
                        >
                            <span
                                aria-hidden="true"
                                className="flex size-8 shrink-0 items-center justify-center rounded-md bg-sidebar-accent text-xs font-medium text-sidebar-accent-foreground"
                            >
                                {initials(name)}
                            </span>
                            <span className="min-w-0 flex-1 truncate font-medium">
                                {name}
                            </span>
                            <ChevronsUpDown className="ml-auto text-muted-foreground" />
                        </SidebarMenuButton>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent
                        className="w-(--radix-dropdown-menu-trigger-width) min-w-56"
                        side={
                            !isMobile && state === 'collapsed' ? 'right' : 'top'
                        }
                        align="end"
                    >
                        <DropdownMenuLabel className="grid font-normal">
                            <span className="truncate font-medium text-foreground">
                                {name}
                            </span>
                            <span className="truncate text-xs text-muted-foreground">
                                {email}
                            </span>
                        </DropdownMenuLabel>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem asChild>
                            <Link href={profileEdit()} onClick={closeSheet}>
                                <UserRound />
                                Profile
                            </Link>
                        </DropdownMenuItem>
                        <DropdownMenuItem asChild>
                            <Link href={appearanceEdit()} onClick={closeSheet}>
                                <SunMoon />
                                Appearance
                            </Link>
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem asChild>
                            <Link
                                href={logout()}
                                as="button"
                                className="w-full"
                                onClick={() => router.flushAll()}
                            >
                                <LogOut />
                                Log out
                            </Link>
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </SidebarMenuItem>
        </SidebarMenu>
    );
}
