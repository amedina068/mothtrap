import { fireEvent, render, screen } from '@testing-library/react';
import type { FormEvent } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { Button } from '@/components/ui/button';

// B-018: a false child next to the children made Slot throw, so every
// page with an asChild button rendered blank.
describe('Button', () => {
    it('renders its child element when asChild is set', () => {
        render(
            <Button asChild>
                <a href="/projects">Projects</a>
            </Button>,
        );

        const link = screen.getByRole('link', { name: 'Projects' });
        expect(link).toHaveAttribute('href', '/projects');
        expect(link).toHaveAttribute('data-slot', 'button');
        expect(screen.queryByRole('button')).not.toBeInTheDocument();
    });

    it('renders its child element alone when asChild and loading are set', () => {
        render(
            <Button asChild loading>
                <a href="/projects">Projects</a>
            </Button>,
        );

        const link = screen.getByRole('link', { name: 'Projects' });
        expect(link).toHaveAttribute('aria-busy', 'true');
        expect(
            screen.queryByRole('status', { hidden: true }),
        ).not.toBeInTheDocument();
    });

    it('marks the button busy and shows a spinner while loading', () => {
        render(<Button loading>Save</Button>);

        const button = screen.getByRole('button', { name: 'Save' });
        expect(button).toHaveAttribute('aria-disabled', 'true');
        expect(button).toHaveAttribute('aria-busy', 'true');
        expect(
            screen.getByRole('status', { hidden: true }),
        ).toBeInTheDocument();
    });

    // B-039: Chromium takes the focus from a disabled element. A loading
    // button stays focusable, so a keyboard user does not lose the place.
    it('keeps the focus on the button when loading starts', () => {
        const { rerender } = render(<Button>Pause</Button>);
        const button = screen.getByRole('button', { name: 'Pause' });
        button.focus();

        rerender(<Button loading>Pause</Button>);

        expect(button).not.toHaveAttribute('disabled');
        expect(button).toHaveFocus();
    });

    it('ignores a click while loading', () => {
        const onClick = vi.fn();
        render(
            <Button loading onClick={onClick}>
                Pause
            </Button>,
        );

        fireEvent.click(screen.getByRole('button', { name: 'Pause' }));

        expect(onClick).not.toHaveBeenCalled();
    });

    it('does not submit its form while loading', () => {
        const onSubmit = vi.fn((event: FormEvent) => event.preventDefault());
        render(
            <form onSubmit={onSubmit}>
                <Button type="submit" loading>
                    Save
                </Button>
            </form>,
        );

        fireEvent.click(screen.getByRole('button', { name: 'Save' }));

        expect(onSubmit).not.toHaveBeenCalled();
    });

    it('ignores a click on an asChild element while loading', () => {
        const onClick = vi.fn();
        render(
            <Button asChild loading>
                <a href="/projects" onClick={onClick}>
                    Projects
                </a>
            </Button>,
        );

        const link = screen.getByRole('link', { name: 'Projects' });
        fireEvent.click(link);

        expect(link).toHaveAttribute('aria-disabled', 'true');
        expect(onClick).not.toHaveBeenCalled();
    });

    it('keeps the native disabled attribute when it is not loading', () => {
        const onClick = vi.fn();
        render(
            <Button disabled onClick={onClick}>
                Save
            </Button>,
        );

        const button = screen.getByRole('button', { name: 'Save' });
        fireEvent.click(button);

        expect(button).toBeDisabled();
        expect(button).not.toHaveAttribute('aria-disabled');
        expect(onClick).not.toHaveBeenCalled();
    });

    it('calls onClick when it is not loading', () => {
        const onClick = vi.fn();
        render(<Button onClick={onClick}>Save</Button>);

        fireEvent.click(screen.getByRole('button', { name: 'Save' }));

        expect(onClick).toHaveBeenCalledOnce();
    });

    it('is enabled and shows no spinner when it is not loading', () => {
        render(<Button>Save</Button>);

        const button = screen.getByRole('button', { name: 'Save' });
        expect(button).toBeEnabled();
        expect(button).not.toHaveAttribute('aria-busy');
        expect(
            screen.queryByRole('status', { hidden: true }),
        ).not.toBeInTheDocument();
    });
});
