import { Head, Link } from '@inertiajs/react';

import AppLayout from '@/layouts/AppLayout';
import { index as issuesIndex } from '@/routes/projects/issues';
import type { ProjectRef } from '@/types/rustybar';

/**
 * A bare project list for the walking skeleton. B1g ports the full page.
 */
export default function Index({ projects }: { projects: ProjectRef[] }) {
    return (
        <AppLayout>
            <Head title="Projects" />

            <div className="flex flex-col gap-6">
                <h1 className="text-xl font-semibold tracking-tight">
                    Projects
                </h1>

                {projects.length > 0 ? (
                    <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                        {projects.map((project) => (
                            <li key={project.id}>
                                <Link
                                    href={issuesIndex(project.id)}
                                    className="block rounded-xl bg-card px-4 py-3 font-medium break-words text-card-foreground shadow-sm ring-1 ring-border/60 transition-shadow outline-none hover:shadow-md focus-visible:ring-[3px] focus-visible:ring-ring/50"
                                >
                                    {project.name}
                                </Link>
                            </li>
                        ))}
                    </ul>
                ) : (
                    <p className="text-sm text-muted-foreground">
                        No projects yet.
                    </p>
                )}
            </div>
        </AppLayout>
    );
}
