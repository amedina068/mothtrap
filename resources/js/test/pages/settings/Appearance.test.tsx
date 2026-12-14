import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import Appearance from '@/pages/settings/Appearance';

vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));

vi.mock('@/layouts/SettingsLayout', () => ({
    default: ({ children }: { children: ReactNode }) => <main>{children}</main>,
}));

beforeEach(() => {
    localStorage.clear();
    document.cookie = 'appearance=;path=/;max-age=0';
    document.documentElement.classList.remove('dark');
});

describe('Appearance', () => {
    it('has one h1 and the theme as a radio group', () => {
        render(<Appearance />);

        expect(
            screen.getByRole('heading', {
                level: 1,
                name: 'Appearance settings',
            }),
        ).toBeInTheDocument();
        const group = screen.getByRole('radiogroup', { name: 'Theme' });
        expect(group).toBeInTheDocument();
        expect(screen.getByRole('radio', { name: 'System' })).toBeChecked();
    });

    it('applies dark mode at once and keeps it for the next load', () => {
        render(<Appearance />);

        fireEvent.click(screen.getByRole('radio', { name: 'Dark' }));

        expect(screen.getByRole('radio', { name: 'Dark' })).toBeChecked();
        expect(document.documentElement).toHaveClass('dark');
        expect(localStorage.getItem('appearance')).toBe('dark');
        expect(document.cookie).toContain('appearance=dark');
    });

    it('starts with the saved choice', () => {
        localStorage.setItem('appearance', 'light');
        render(<Appearance />);

        expect(screen.getByRole('radio', { name: 'Light' })).toBeChecked();
    });
});
