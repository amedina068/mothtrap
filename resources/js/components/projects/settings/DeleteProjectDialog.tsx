import { useState } from 'react';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { Field } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import { useMutation } from '@/hooks/use-mutation';
import { destroy } from '@/routes/projects';
import type { ProjectRef } from '@/types/projects';

/**
 * The "Delete the project" button and its confirm dialog. The user types
 * the project name, because the server needs it as `confirm_name`. After
 * the delete, the server goes to the projects page.
 */
export function DeleteProjectDialog({ project }: { project: ProjectRef }) {
    const [open, setOpen] = useState(false);
    const [typed, setTyped] = useState('');
    const [error, setError] = useState<string>();
    const { run, processing } = useMutation();
    const matches = typed === project.name;

    function changeOpen(next: boolean): void {
        setOpen(next);

        if (!next) {
            setTyped('');
            setError(undefined);
        }
    }

    function confirm(): void {
        if (!matches) {
            return;
        }

        run('delete', destroy(project.id), {
            data: { confirm_name: typed },
            onError: (errors) =>
                setError(
                    errors.confirm_name ??
                        'The project was not deleted. Try again.',
                ),
        });
    }

    return (
        <>
            <div>
                <Button
                    variant="outline"
                    className="text-destructive"
                    onClick={() => setOpen(true)}
                >
                    Delete the project
                </Button>
            </div>
            <ConfirmDialog
                open={open}
                onOpenChange={changeOpen}
                title={`Delete the project ${project.name}?`}
                description="All its issues and events go away. Its keys and alert rules go too. You cannot undo this."
                confirmLabel="Delete the project"
                confirmDisabled={!matches}
                processing={processing('delete')}
                onConfirm={confirm}
            >
                <form
                    noValidate
                    onSubmit={(event) => {
                        event.preventDefault();
                        confirm();
                    }}
                >
                    <Field
                        name="confirm_name"
                        id="confirm-name"
                        label="Project name"
                        hint="Type the project name to confirm."
                        value={typed}
                        onChange={(event) => {
                            setTyped(event.target.value);
                            setError(undefined);
                        }}
                        autoComplete="off"
                        spellCheck={false}
                        error={error}
                    />
                </form>
            </ConfirmDialog>
        </>
    );
}
