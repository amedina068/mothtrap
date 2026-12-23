import { useForm } from '@inertiajs/react';

import { CheckboxRow } from '@/components/common/CheckboxRow';
import { Field } from '@/components/common/Field';
import { SelectField } from '@/components/common/SelectField';
import { Button } from '@/components/ui/button';
import { NativeSelectOption } from '@/components/ui/native-select';
import { store } from '@/routes/integrations/github/app';

type CreateGithubAppFormProps = {
    defaultName: string;
};

/**
 * The form of the instance owner that starts the manifest flow. Mothtrap
 * then shows a page that sends the manifest to GitHub.
 */
export function CreateGithubAppForm({ defaultName }: CreateGithubAppFormProps) {
    const form = useForm({
        account_type: 'organization',
        organization: '',
        host: '',
        name: defaultName,
        public: false,
    });

    return (
        <form
            noValidate
            className="flex flex-col gap-6"
            onSubmit={(event) => {
                event.preventDefault();
                form.transform((data) => ({
                    ...data,
                    organization:
                        data.account_type === 'organization'
                            ? data.organization.trim()
                            : null,
                    host: data.host.trim() || null,
                }));
                form.submit(store());
            }}
        >
            <SelectField
                name="account_type"
                label="Owner of the repositories"
                value={form.data.account_type}
                onChange={(event) =>
                    form.setData('account_type', event.target.value)
                }
                error={form.errors.account_type}
            >
                <NativeSelectOption value="organization">
                    A GitHub organization
                </NativeSelectOption>
                <NativeSelectOption value="user">
                    My personal GitHub account
                </NativeSelectOption>
            </SelectField>
            {form.data.account_type === 'organization' && (
                <Field
                    name="organization"
                    label="GitHub organization"
                    placeholder="acme"
                    autoComplete="off"
                    spellCheck={false}
                    value={form.data.organization}
                    onChange={(event) =>
                        form.setData('organization', event.target.value)
                    }
                    hint="The name in the GitHub URL of the organization. The organization owns the app, and you must be an owner of it on GitHub."
                    error={form.errors.organization}
                />
            )}
            <Field
                name="name"
                label="App name"
                maxLength={34}
                autoComplete="off"
                value={form.data.name}
                onChange={(event) => form.setData('name', event.target.value)}
                hint="App names are unique on github.com. If the name is taken, you can change it on GitHub in the next step."
                error={form.errors.name}
            />
            <Field
                name="host"
                label="GitHub Enterprise Server host (optional)"
                placeholder="github.example.com"
                autoComplete="off"
                spellCheck={false}
                value={form.data.host}
                onChange={(event) => form.setData('host', event.target.value)}
                hint="Leave it empty for github.com. Mothtrap tested GitHub Enterprise Server with fakes only."
                error={form.errors.host}
            />
            <CheckboxRow
                id="public"
                label="Allow other GitHub accounts to install the app"
                hint="Leave it off if one GitHub account has all the repositories. With it off, only the owner of the app can install it."
                checked={form.data.public}
                onChange={(checked) => form.setData('public', checked)}
            />
            <div className="flex flex-col items-start gap-2">
                <Button type="submit" loading={form.processing}>
                    Create the GitHub App
                </Button>
                <p className="text-sm text-muted-foreground">
                    The next page shows the permissions before you go to GitHub.
                </p>
            </div>
        </form>
    );
}
