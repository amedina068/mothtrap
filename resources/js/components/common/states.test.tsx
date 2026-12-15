import {
    act,
    fireEvent,
    render,
    screen,
    waitFor,
} from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { Banner } from '@/components/common/Banner';
import { ConfirmDialog } from '@/components/common/ConfirmDialog';
import { CopyButton, CopyField } from '@/components/common/CopyButton';
import { EmptyState } from '@/components/common/EmptyState';
import { ErrorState } from '@/components/common/ErrorState';
import { PageSkeleton } from '@/components/common/PageSkeleton';

afterEach(() => {
    vi.useRealTimers();
});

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

    it('marks Retry busy while it runs', () => {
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
        expect(retry).toHaveAttribute('aria-disabled', 'true');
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

/** A row whose delete removes the button that opened the dialog. */
function DeleteRow() {
    const [open, setOpen] = useState(false);
    const [deleted, setDeleted] = useState(false);
    const heading = useRef<HTMLHeadingElement>(null);

    return (
        <>
            <h1 ref={heading} tabIndex={-1}>
                Alert rules
            </h1>
            {!deleted && (
                <button type="button" onClick={() => setOpen(true)}>
                    Delete the rule
                </button>
            )}
            <ConfirmDialog
                open={open}
                onOpenChange={setOpen}
                title="Delete the rule Spikes?"
                description="The rule stops at once."
                confirmLabel="Confirm the delete"
                fallbackFocus={heading}
                onConfirm={() => {
                    setDeleted(true);
                    setOpen(false);
                }}
            />
        </>
    );
}

describe('ConfirmDialog', () => {
    it('gives focus to the fallback when the trigger is gone', async () => {
        render(<DeleteRow />);
        const trigger = screen.getByRole('button', { name: 'Delete the rule' });
        trigger.focus();
        fireEvent.click(trigger);

        fireEvent.click(
            screen.getByRole('button', { name: 'Confirm the delete' }),
        );

        expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
        await waitFor(() =>
            expect(
                screen.getByRole('heading', { name: 'Alert rules' }),
            ).toHaveFocus(),
        );
    });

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

    it('marks confirm busy and disables cancel while processing', () => {
        const onOpenChange = vi.fn();
        const onConfirm = vi.fn();
        render(
            <ConfirmDialog
                open
                onOpenChange={onOpenChange}
                title="Remove Ana from the team?"
                description="Ana loses access now."
                confirmLabel="Remove the member"
                onConfirm={onConfirm}
                processing
            />,
        );

        const confirm = screen.getByRole('button', {
            name: 'Remove the member',
        });
        expect(confirm).toHaveAttribute('aria-disabled', 'true');
        expect(confirm).toHaveAttribute('aria-busy', 'true');
        expect(screen.getByRole('button', { name: 'Cancel' })).toBeDisabled();

        fireEvent.click(confirm);
        expect(onConfirm).not.toHaveBeenCalled();

        fireEvent.keyDown(screen.getByRole('alertdialog'), { key: 'Escape' });
        expect(onOpenChange).not.toHaveBeenCalled();
    });

    it('shows extra content and can disable the confirm button', () => {
        render(
            <ConfirmDialog
                open
                onOpenChange={() => {}}
                title="Delete the project Web?"
                description="All its issues and events go away."
                confirmLabel="Delete the project"
                onConfirm={() => {}}
                confirmDisabled
            >
                <label>
                    Project name
                    <input />
                </label>
            </ConfirmDialog>,
        );

        expect(
            screen
                .getByRole('alertdialog')
                .contains(screen.getByLabelText('Project name')),
        ).toBe(true);
        expect(
            screen.getByRole('button', { name: 'Delete the project' }),
        ).toBeDisabled();
        expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    });
});

describe('Banner', () => {
    it('shows a destructive message as an alert with a list of errors', () => {
        render(
            <Banner variant="destructive" title="The code did not match.">
                <ul>
                    <li>Enter the 6-digit code.</li>
                </ul>
            </Banner>,
        );

        const alert = screen.getByRole('alert');
        expect(alert).toHaveTextContent('The code did not match.');
        expect(alert).toHaveTextContent('Enter the 6-digit code.');
    });

    it('shows an info message as a status', () => {
        render(
            <Banner
                title="Mail is set to log."
                action={<a href="/settings">Open the settings</a>}
            />,
        );

        const status = screen.getByRole('status');
        expect(status).toHaveTextContent('Mail is set to log.');
        expect(
            screen.getByRole('link', { name: 'Open the settings' }),
        ).toBeInTheDocument();
    });

    it('shows a warning as a status when the role says so', () => {
        render(
            <Banner variant="warning" role="status" title="Mail is logged." />,
        );

        expect(screen.getByRole('status')).toHaveTextContent('Mail is logged.');
        expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    });
});

describe('CopyButton', () => {
    it('copies the value and announces Copied in the live region', async () => {
        vi.useFakeTimers();
        const writeText = vi.fn().mockResolvedValue(undefined);
        Object.defineProperty(navigator, 'clipboard', {
            value: { writeText },
            configurable: true,
        });
        render(<CopyButton value="https://key@example.com/1" label="Copy" />);

        const status = screen.getByRole('status');
        expect(status).toBeEmptyDOMElement();

        await act(async () => {
            fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
        });
        expect(writeText).toHaveBeenCalledWith('https://key@example.com/1');
        expect(status).toHaveTextContent('Copied');

        act(() => {
            vi.advanceTimersByTime(2000);
        });
        expect(status).toBeEmptyDOMElement();
    });

    it('copies through a text field when the clipboard API fails', async () => {
        Object.defineProperty(navigator, 'clipboard', {
            value: { writeText: vi.fn().mockRejectedValue(new Error()) },
            configurable: true,
        });
        const execCommand = vi.fn().mockReturnValue(true);
        Object.defineProperty(document, 'execCommand', {
            value: execCommand,
            configurable: true,
        });
        render(<CopyButton value="token-example" />);

        await act(async () => {
            fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
        });
        expect(execCommand).toHaveBeenCalledWith('copy');
        expect(screen.getByRole('status')).toHaveTextContent('Copied');
        expect(document.querySelector('textarea')).not.toBeInTheDocument();
    });

    it('announces a failure when the browser refuses the copy', async () => {
        Object.defineProperty(navigator, 'clipboard', {
            value: { writeText: vi.fn().mockRejectedValue(new Error()) },
            configurable: true,
        });
        Object.defineProperty(document, 'execCommand', {
            value: vi.fn().mockReturnValue(false),
            configurable: true,
        });
        render(<CopyButton value="token-example" />);

        await act(async () => {
            fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
        });
        expect(screen.getByRole('status')).toHaveTextContent(
            'The copy failed. Select the text and copy it.',
        );
    });

    it('shows the value in a field with a named copy button', () => {
        render(
            <CopyField
                value="https://key@example.com/1"
                label="Copy the DSN"
                muted
            />,
        );

        const value = screen.getByText('https://key@example.com/1');
        expect(value).toHaveAttribute('title', 'https://key@example.com/1');
        expect(value).toHaveClass('text-muted-foreground');
        expect(
            screen.getByRole('button', { name: 'Copy the DSN' }),
        ).toBeInTheDocument();
    });

    it('shows the label as visible text with showLabel', () => {
        render(<CopyButton value="trace" label="Copy the trace" showLabel />);

        const button = screen.getByRole('button', { name: 'Copy the trace' });
        expect(button).toHaveTextContent('Copy the trace');
        expect(button).not.toHaveAttribute('aria-label');
    });
});
