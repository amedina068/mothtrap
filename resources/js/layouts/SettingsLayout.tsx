import { Link, usePage } from '@inertiajs/react';
import { Palette, ShieldCheck, UserRound } from 'lucide-react';
import type { ReactNode } from 'react';

import AppLayout from '@/layouts/AppLayout';
import { isCurrent } from '@/lib/nav';
import { cn } from '@/lib/utils';
import { edit as appearanceEdit } from '@/routes/appearance';
import { edit as profileEdit } from '@/routes/profile';
import { edit as securityEdit } from '@/routes/security';
import type { NavItem } from '@/types/navigation';

/**
 * The account pages of the signed-in user. The project nav already has
 * "Settings", so this area is "Account".
 */
const accountNav: NavItem[] = [
    { title: 'Profile', href: profileEdit().url, icon: UserRound },
    { title: 'Security', href: securityEdit().url, icon: ShieldCheck },
    { title: 'Appearance', href: appearanceEdit().url, icon: Palette },
];

/** The shell, the "Account" title and the account nav around a page. */
export default function SettingsLayout({ children }: { children: ReactNode }) {
    const { url } = usePage();
    const current = accountNav.find((item) => isCurrent(item, url));

    return (
        <AppLayout
            breadcrumbs={[
                { title: 'Account', href: accountNav[0].href },
                ...(current ? [current] : []),
            ]}
        >
            <div className="flex flex-col gap-8">
                <h1 className="text-xl font-semibold tracking-tight">
                    Account
                </h1>

                <div className="flex flex-col gap-8 lg:flex-row lg:gap-12">
                    <nav aria-label="Account" className="lg:w-48 lg:shrink-0">
                        <ul className="flex flex-wrap gap-1 lg:flex-col">
                            {accountNav.map((item) => {
                                const active = item === current;

                                return (
                                    <li key={item.title}>
                                        <Link
                                            href={item.href}
                                            aria-current={
                                                active ? 'page' : undefined
                                            }
                                            className={cn(
                                                'flex h-10 items-center gap-2 rounded-md px-3 text-sm font-medium focus-ring outline-none [&>svg]:size-4',
                                                active
                                                    ? 'bg-accent text-accent-foreground [&>svg]:text-primary'
                                                    : 'text-muted-foreground hover:bg-accent hover:text-accent-foreground',
                                            )}
                                        >
                                            <item.icon aria-hidden="true" />
                                            {item.title}
                                        </Link>
                                    </li>
                                );
                            })}
                        </ul>
                    </nav>

                    <section className="max-w-2xl min-w-0 flex-1">
                        {children}
                    </section>
                </div>
            </div>
        </AppLayout>
    );
}
