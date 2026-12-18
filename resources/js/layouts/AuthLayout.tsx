import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import AppLogo from '@/components/app/AppLogo';
import { home } from '@/routes';

type AuthLayoutProps = {
    title: string;
    description?: string;
    /**
     * A message of the server, for example "We have emailed your password
     * reset link." The live region is always on the page, so a screen
     * reader reads a message that comes after a submit on the same page.
     * A message that comes with a page change (for example the login page
     * after a password reset) mounts with the region and is not read. When
     * the region is empty, it is absolute: it takes no gap, and it stays a
     * live region.
     */
    status?: string;
    children: ReactNode;
};

export default function AuthLayout({
    title,
    description,
    status,
    children,
}: AuthLayoutProps) {
    return (
        <main className="flex min-h-svh flex-col items-center justify-center bg-background px-4 py-10 sm:px-6">
            <div className="flex w-full max-w-xs flex-col gap-8">
                <div className="flex flex-col items-center gap-6 text-center">
                    <Link
                        href={home()}
                        className="rounded-md focus-ring outline-none"
                    >
                        <AppLogo />
                    </Link>
                    <div className="flex flex-col gap-2">
                        <h1 className="text-xl font-semibold">{title}</h1>
                        {description && (
                            <p className="text-sm text-muted-foreground">
                                {description}
                            </p>
                        )}
                    </div>
                </div>
                <div role="status" className="empty:absolute">
                    {status && (
                        <p className="rounded-md bg-muted px-4 py-3 text-center text-sm font-medium">
                            {status}
                        </p>
                    )}
                </div>
                {children}
            </div>
        </main>
    );
}
