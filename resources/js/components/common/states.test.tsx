import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { EmptyState } from '@/components/common/EmptyState';
import { ErrorState } from '@/components/common/ErrorState';
import { PageSkeleton } from '@/components/common/PageSkeleton';

describe('EmptyState', () => {
    it('shows the title, the description and the first-run action', () => {
        render(
            <EmptyState
                title="No projects yet"
                description="Create a project to get a DSN."
                action={<a href="/projects/create">Create a project</a>}
            />,
        );

        expect(screen.getByText('No projects yet')).toBeInTheDocument();
        expect(
            screen.getByText('Create a project to get a DSN.'),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Create a project' }),
        ).toBeInTheDocument();
    });

    it('clears the filters when no result matches', () => {
        const onClearFilters = vi.fn();
        render(
            <EmptyState
                variant="no-results"
                title="No issues match these filters"
                onClearFilters={onClearFilters}
            />,
        );

        fireEvent.click(
            screen.getByRole('button', { name: 'Clear the filters' }),
        );
        expect(onClearFilters).toHaveBeenCalledOnce();
    });

    it('uses the clear label from the props', () => {
        render(
            <EmptyState
                variant="no-results"
                title="No releases match"
                onClearFilters={() => {}}
                clearLabel="Show all releases"
            />,
        );

        expect(
            screen.getByRole('button', { name: 'Show all releases' }),
        ).toBeInTheDocument();
    });

    it('shows no action for a permission state', () => {
        render(
            <EmptyState
                variant="permission"
                title="Only admins can see the keys"
                description="Ask an admin for access."
            />,
        );

        expect(screen.getByText('Ask an admin for access.')).toBeVisible();
        expect(screen.queryByRole('button')).not.toBeInTheDocument();
    });
});

describe('ErrorState', () => {
    it('says what happened and calls Retry', () => {
        const onRetry = vi.fn();
        render(
            <ErrorState
                title="The issues did not load."
                description="Check the connection, then try again."
                onRetry={onRetry}
            />,
        );

        expect(screen.getByRole('alert')).toHaveTextContent(
            'The issues did not load.',
        );
        fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
        expect(onRetry).toHaveBeenCalledOnce();
    });

    it('disables Retry while it runs', () => {
        render(
            <ErrorState
                title="Failed."
                onRetry={() => {}}
                retrying
                retryLabel="Load the issues again"
            />,
        );

        const retry = screen.getByRole('button', {
            name: 'Load the issues again',
        });
        expect(retry).toBeDisabled();
        expect(retry).toHaveAttribute('aria-busy', 'true');
    });
});

describe('PageSkeleton', () => {
    it('tells assistive technology that the page loads', () => {
        render(<PageSkeleton variant="list" />);

        const status = screen.getByRole('status');
        expect(status).toHaveAttribute('aria-busy', 'true');
        expect(status).toHaveTextContent('Loading');
    });

    it.each(['list', 'detail', 'form', 'section'] as const)(
        'renders the %s variant with the label from the props',
        (variant) => {
            render(
                <PageSkeleton
                    variant={variant}
                    rows={2}
                    label="Loading the issues"
                />,
            );

            expect(screen.getByRole('status')).toHaveTextContent(
                'Loading the issues',
            );
        },
    );
});

function DeleteProject() {
    const [open, setOpen] = useState(false);

    return (
        <>
            <button type="button" onClick={() => setOpen(true)}>
                Delete the project
            </button>
            <ConfirmDialog
                open={open}
                onOpenChange={setOpen}
                title="Delete the project Web?"
                description="Its issues and events are deleted now."
                confirmLabel="Delete the project"
                onConfirm={() => {}}
            />
        </>
    );
}

describe('ConfirmDialog', () => {
    it('names the object and the result and puts focus on Cancel', () => {
        render(<DeleteProject />);
        fireEvent.click(
            screen.getByRole('button', { name: 'Delete the project' }),
        );

        const dialog = screen.getByRole('alertdialog', {
            name: 'Delete the project Web?',
        });
        expect(dialog).toHaveAccessibleDescription(
            'Its issues and events are deleted now.',
        );
        expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    });

    it('closes on Escape and gives focus back to the trigger', async () => {
        render(<DeleteProject />);
        const trigger = screen.getByRole('button', {
            name: 'Delete the project',
        });
        trigger.focus();
        fireEvent.click(trigger);

        fireEvent.keyDown(screen.getByRole('alertdialog'), { key: 'Escape' });
        expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
        await waitFor(() => expect(trigger).toHaveFocus());
    });

    it('calls onConfirm and keeps the dialog open', () => {
        const onConfirm = vi.fn();
        render(
            <ConfirmDialog
                open
                onOpenChange={() => {}}
                title="Rotate the DSN of Web?"
                description="The old DSN stops working now."
                confirmLabel="Rotate the DSN"
                cancelLabel="Keep the DSN"
                onConfirm={onConfirm}
                destructive={false}
            />,
        );

        const confirm = screen.getByRole('button', { name: 'Rotate the DSN' });
        expect(confirm).toHaveAttribute('data-variant', 'default');
        expect(
            screen.getByRole('button', { name: 'Keep the DSN' }),
        ).toBeInTheDocument();
        fireEvent.click(confirm);
        expect(onConfirm).toHaveBeenCalledOnce();
        expect(screen.getByRole('alertdialog')).toBeInTheDocument();
    });

    it('disables both buttons and shows a spinner while processing', () => {
        const onOpenChange = vi.fn();
        render(
            <ConfirmDialog
                open
                onOpenChange={onOpenChange}
                title="Remove Ana from the team?"
                description="Ana loses access now."
                confirmLabel="Remove the member"
                onConfirm={() => {}}
                processing
            />,
        );

        const confirm = screen.getByRole('button', {
            name: 'Remove the member',
        });
        expect(confirm).toBeDisabled();
        expect(confirm).toHaveAttribute('aria-busy', 'true');
        expect(screen.getByRole('button', { name: 'Cancel' })).toBeDisabled();

        fireEvent.keyDown(screen.getByRole('alertdialog'), { key: 'Escape' });
        expect(onOpenChange).not.toHaveBeenCalled();
    });
});
