import { useForm } from '@inertiajs/react';
import type { FormEvent, KeyboardEvent } from 'react';
import { useId } from 'react';

import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { Textarea } from '@/components/ui/textarea';
import { store as storeComment } from '@/routes/projects/issues/comments';

/** The server limit of a comment, in characters. */
export const COMMENT_MAX_LENGTH = 10_000;

type CommentFormProps = { projectId: number; issueId: number };

/**
 * The comment input of the issue page. Control or Command with Enter sends
 * the comment. The button waits with a spinner while the request runs.
 */
export function CommentForm({ projectId, issueId }: CommentFormProps) {
    const id = useId();
    const form = useForm({ body: '' });
    const empty = form.data.body.trim() === '';

    const submit = (event?: FormEvent) => {
        event?.preventDefault();

        if (empty || form.processing) {
            return;
        }

        form.submit(storeComment({ project: projectId, issue: issueId }), {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => form.reset(),
        });
    };

    const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
        if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
            submit();
        }
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-2">
            <Label htmlFor={`${id}-body`}>Add a comment</Label>
            <Textarea
                id={`${id}-body`}
                name="body"
                rows={3}
                maxLength={COMMENT_MAX_LENGTH}
                value={form.data.body}
                aria-invalid={form.errors.body ? true : undefined}
                aria-describedby={form.errors.body ? `${id}-error` : undefined}
                onChange={(event) => form.setData('body', event.target.value)}
                onKeyDown={onKeyDown}
            />
            {form.errors.body && (
                <p id={`${id}-error`} className="text-sm text-destructive">
                    {form.errors.body}
                </p>
            )}
            <div className="flex justify-end">
                <Button
                    type="submit"
                    size="sm"
                    loading={form.processing}
                    disabled={empty || form.processing}
                >
                    Post the comment
                </Button>
            </div>
        </form>
    );
}
