import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { SafeLink, safeUrl } from '@/components/issues/detail/SafeLink';

describe('SafeLink', () => {
    it('renders a javascript URL as text', () => {
        render(<SafeLink href="javascript:alert(1)" />);

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
        expect(screen.getByText('javascript:alert(1)')).toBeInTheDocument();
    });

    it('links an https URL in a new tab with no opener', () => {
        render(<SafeLink href="https://shop.example.com/checkout?page=2" />);

        const link = screen.getByRole('link', {
            name: 'https://shop.example.com/checkout?page=2',
        });
        expect(link).toHaveAttribute(
            'href',
            'https://shop.example.com/checkout?page=2',
        );
        expect(link).toHaveAttribute('target', '_blank');
        expect(link).toHaveAttribute('rel', 'noopener noreferrer');
    });

    it('shows other values as text', () => {
        render(
            <>
                <SafeLink href="data:text/html,<b>x</b>" />
                <SafeLink href="/relative/path" />
                <SafeLink href={{ url: 'https://example.com' }} />
            </>,
        );

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
        expect(screen.getByText('/relative/path')).toBeInTheDocument();
        expect(
            screen.getByText('{"url":"https://example.com"}'),
        ).toBeInTheDocument();
    });

    it('accepts only http and https in safeUrl', () => {
        expect(safeUrl('http://localhost:8000/x')).toBe(
            'http://localhost:8000/x',
        );
        expect(safeUrl(' JAVASCRIPT:alert(1)')).toBeNull();
        expect(safeUrl('vbscript:msgbox')).toBeNull();
        expect(safeUrl(42)).toBeNull();
    });
});
