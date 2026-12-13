import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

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

    it('disables the button and shows a spinner while loading', () => {
        render(<Button loading>Save</Button>);

        const button = screen.getByRole('button', { name: 'Save' });
        expect(button).toBeDisabled();
        expect(button).toHaveAttribute('aria-busy', 'true');
        expect(
            screen.getByRole('status', { hidden: true }),
        ).toBeInTheDocument();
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
