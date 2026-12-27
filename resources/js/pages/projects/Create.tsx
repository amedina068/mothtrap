import { Head, useForm } from '@inertiajs/react';

import { GeneralForm } from '@/components/projects/settings/GeneralForm';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import {
    create as projectsCreate,
    index as projectsIndex,
    store,
} from '@/routes/projects';
import type { GeneralValues, PlatformOption } from '@/types/projects';

export default function Create({ platforms }: { platforms: PlatformOption[] }) {
    const form = useForm<GeneralValues>({
        name: '',
        platform: null,
    });

    return (
        <AppLayout
            breadcrumbs={[
                { title: 'Projects', href: projectsIndex() },
                { title: 'New project', href: projectsCreate() },
            ]}
        >
            <Head title="New project" />

            <div className="flex max-w-2xl flex-col gap-8">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">New project</h1>
                    <p className="text-muted-foreground sm:text-sm">
                        A project receives the errors of one app.
                    </p>
                </div>

                {/* The server validates. The fields show its text. */}
                <form
                    noValidate
                    className="flex flex-col gap-8"
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.submit(store());
                    }}
                >
                    <GeneralForm
                        data={form.data}
                        errors={form.errors}
                        onChange={(field, value) => form.setData(field, value)}
                        platforms={platforms}
                    />
                    <div>
                        <Button type="submit" loading={form.processing}>
                            Create the project
                        </Button>
                    </div>
                </form>
            </div>
        </AppLayout>
    );
}
