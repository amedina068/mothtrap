import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Field } from '@/components/common/Field';
import { SaveFailureBanner } from '@/components/common/SaveFailureBanner';
import { Button } from '@/components/ui/button';
import { useSaveFailure } from '@/hooks/use-request-failure';
import { update } from '@/routes/organization';

/** Changes the name of the organization. Only an owner sees it. */
export function OrganizationNameForm({ name }: { name: string }) {
    const form = useForm({ name });
    const { failure, clear, handlers } = useSaveFailure();

    function submit(event: FormEvent): void {
        event.preventDefault();
        clear();
        form.submit(update(), {
            preserveScroll: true,
            preserveState: true,
            ...handlers,
        });
    }

    return (
        <section
            aria-labelledby="organization-heading"
            className="flex flex-col gap-4"
        >
            <h2
                id="organization-heading"
                className="font-medium text-foreground"
            >
                Organization
            </h2>
            <form
                aria-labelledby="organization-heading"
                noValidate
                onSubmit={submit}
                className="flex flex-col gap-4"
            >
                <div className="grid gap-4 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-start">
                    <Field
                        name="name"
                        id="organization-name"
                        label="Organization name"
                        required
                        maxLength={255}
                        autoComplete="organization"
                        value={form.data.name}
                        onChange={(event) =>
                            form.setData('name', event.target.value)
                        }
                        hint="The menu and the invitations show it."
                        error={form.errors.name}
                    />
                    {/* The top margin puts the button on the row of the input. */}
                    <Button
                        type="submit"
                        variant="outline"
                        loading={form.processing}
                        className="sm:mt-5.5"
                    >
                        Save the name
                    </Button>
                </div>
                <SaveFailureBanner
                    title="The name was not saved."
                    failure={failure}
                    processing={form.processing}
                />
            </form>
        </section>
    );
}
