import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { buttonVariants } from '@/components/ui/button';
import { home, logout } from '@/routes';
import { index as projectsIndex } from '@/routes/projects';

const navLinkClass =
    'rounded-md px-3 py-2 text-sm font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50 aria-[current=page]:text-foreground';

/**
 * The bare shell of the signed-in pages. B1e adds the sidebar and B1f adds
 * the breadcrumbs and the skip link.
 */
export default function AppLayout({ children }: { children: ReactNode }) {
    const { url, props } = usePage();
    const onProjects = url === '/projects' || url.startsWith('/projects?');

    return (
        <div className="flex min-h-svh flex-col bg-background">
            <header className="border-b border-border/60">
                <div className="mx-auto flex h-14 w-full max-w-6xl items-center gap-4 px-4 sm:px-6">
                    <Link
                        href={home()}
                        className="rounded-md text-base font-semibold tracking-tight outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
                    >
                        rustybar
                    </Link>
                    <nav aria-label="Main">
                        <ul className="flex items-center gap-1">
                            <li>
                                <Link
                                    href={projectsIndex()}
                                    className={navLinkClass}
                                    aria-current={
                                        onProjects ? 'page' : undefined
                                    }
                                >
                                    Projects
                                </Link>
                            </li>
                        </ul>
                    </nav>
                    <div className="ml-auto flex min-w-0 items-center gap-3">
                        <span className="hidden truncate text-sm text-muted-foreground sm:inline">
                            {props.auth.user.name}
                        </span>
                        <Link
                            href={logout()}
                            as="button"
                            className={buttonVariants({ variant: 'ghost' })}
                        >
                            Log out
                        </Link>
                    </div>
                </div>
            </header>
            <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-8 sm:px-6">
                {children}
            </main>
        </div>
    );
}
