import { Link, usePage } from '@inertiajs/react';
import { Bot, KeyRound, Palette, ShieldCheck, UserRound } from 'lucide-react';
import type { ReactNode } from 'react';

import AppLayout from '@/layouts/AppLayout';
import { isCurrent } from '@/lib/nav';
import { cn } from '@/lib/utils';
import { index as agentsIndex } from '@/routes/agents';
import { edit as appearanceEdit } from '@/routes/appearance';
import { edit as profileEdit } from '@/routes/profile';
import { edit as securityEdit } from '@/routes/security';
import { index as tokensIndex } from '@/routes/tokens';
import type { NavItem } from '@/types/navigation';

/**
 * The account pages of the signed-in user. The project nav already has
 * "Settings", so this area is "Account".
 */
const accountNav: NavItem[] = [
    { title: 'Profile', href: profileEdit().url, icon: UserRound },
    { title: 'Security', href: securityEdit().url, icon: ShieldCheck },
    { title: 'API tokens', href: tokensIndex().url, icon: KeyRound },
    { title: 'AI agents (MCP)', href: agentsIndex().url, icon: Bot },
    { title: 'Appearance', href: appearanceEdit().url, icon: Palette },
];

/**
 * The shell and the account nav above a page. The breadcrumbs already
 * name the "Account" area, so the nav has no visible label of its own.
 * Each account page owns its h1, so the focus after a navigation announces
 * the page. The nav is a row above the page, so the h1 starts at the same
 * x position as on every other page.
 */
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
                <div className="flex flex-col gap-2">
                    <nav aria-label="Account" className="-ml-3">
                        <ul className="flex flex-wrap gap-1">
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
                </div>

                <section className="max-w-2xl min-w-0">{children}</section>
            </div>
        </AppLayout>
    );
}
