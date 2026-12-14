import { fireEvent, render, screen, within } from '@testing-library/react';
import { createRef, type ComponentProps } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { Pagination } from '@/components/common/Pagination';
import type { PageMeta } from '@/types/common';

const page = vi.hoisted(() => ({ url: '/' }));

vi.mock('@inertiajs/react', () => ({
    usePage: () => page,
    // The visit options become data attributes, so a test can read them.
    // A click stands for a visit that loads: it calls `onSuccess`.
    Link: ({
        children,
        href,
        only,
        preserveScroll,
        onSuccess,
        ...props
    }: ComponentProps<'a'> & {
        only?: string[];
        preserveScroll?: boolean;
        onSuccess?: () => void;
    }) => (
        <a
            href={href}
            data-only={only?.join(',')}
            data-preserve-scroll={preserveScroll?.toString()}
            onClick={(event) => {
                event.preventDefault();
                onSuccess?.();
            }}
            {...props}
        >
            {children}
        </a>
    ),
}));

function meta(overrides: Partial<PageMeta> = {}): PageMeta {
    return {
        per_page: 25,
        total: 340,
        next_cursor: '3',
        prev_cursor: '1',
        from: 26,
        to: 50,
        ...overrides,
    };
}

beforeEach(() => {
    page.url = '/projects/7/issues?status=resolved&tag%5B%5D=os%3Alinux&page=2';
});

describe('Pagination', () => {
    it('links to the previous and the next page and keeps the filters', () => {
        render(<Pagination meta={meta()} />);

        const nav = screen.getByRole('navigation', { name: 'Pagination' });
        const previous = within(nav).getByRole('link', {
            name: 'Previous page',
        });
        const next = within(nav).getByRole('link', { name: 'Next page' });

        expect(previous).toHaveAttribute(
            'href',
            '/projects/7/issues?status=resolved&tag%5B%5D=os%3Alinux&page=1',
        );
        expect(previous).toHaveAttribute('rel', 'prev');
        expect(next).toHaveAttribute(
            'href',
            '/projects/7/issues?status=resolved&tag%5B%5D=os%3Alinux&page=3',
        );
        expect(next).toHaveAttribute('rel', 'next');
    });

    it('shows the range and the total when the total is known', () => {
        render(<Pagination meta={meta()} />);

        expect(screen.getByText('26-50 of 340')).toBeInTheDocument();
        expect(screen.getByText('Showing 26 to 50 of 340')).toHaveClass(
            'sr-only',
        );
    });

    it('formats large numbers with separators', () => {
        render(
            <Pagination meta={meta({ from: 1201, to: 1225, total: 12840 })} />,
        );

        expect(screen.getByText('1,201-1,225 of 12,840')).toBeInTheDocument();
    });

    it('hides the count when the total is null', () => {
        render(<Pagination meta={meta({ total: null })} />);

        expect(screen.queryByText(/ of /)).not.toBeInTheDocument();
        expect(screen.getByRole('link', { name: 'Next page' })).toBeVisible();
    });

    it('hides Next on the last page', () => {
        render(<Pagination meta={meta({ next_cursor: null })} />);

        expect(
            screen.queryByRole('link', { name: 'Next page' }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Previous page' }),
        ).toBeInTheDocument();
    });

    it('hides Previous on the first page', () => {
        render(<Pagination meta={meta({ prev_cursor: null })} />);

        expect(
            screen.queryByRole('link', { name: 'Previous page' }),
        ).not.toBeInTheDocument();
        expect(
            screen.getByRole('link', { name: 'Next page' }),
        ).toBeInTheDocument();
    });

    it('renders nothing when there is only one page', () => {
        const { container } = render(
            <Pagination
                meta={meta({ next_cursor: null, prev_cursor: null })}
            />,
        );

        expect(container).toBeEmptyDOMElement();
    });

    it('puts the cursor in the parameter from the props', () => {
        page.url = '/api/issues?status=unresolved';
        render(
            <Pagination
                meta={meta({ next_cursor: 'eyJpZCI6NDJ9' })}
                param="cursor"
            />,
        );

        expect(screen.getByRole('link', { name: 'Next page' })).toHaveAttribute(
            'href',
            '/api/issues?status=unresolved&cursor=eyJpZCI6NDJ9',
        );
    });

    it('gives each link the visit options of its href', () => {
        const visit = vi.fn(() => ({
            only: ['issues'],
            preserveScroll: false,
        }));
        render(<Pagination meta={meta()} visit={visit} />);

        for (const name of ['Previous page', 'Next page']) {
            const link = screen.getByRole('link', { name });
            expect(link).toHaveAttribute('data-only', 'issues');
            expect(link).toHaveAttribute('data-preserve-scroll', 'false');
            expect(visit).toHaveBeenCalledWith(link.getAttribute('href'));
        }
    });

    it('makes a full visit when no visit options are given', () => {
        render(<Pagination meta={meta()} />);

        expect(
            screen.getByRole('link', { name: 'Next page' }),
        ).not.toHaveAttribute('data-only');
    });

    it('moves the focus to the target after a page loads (B-044)', () => {
        const onSuccess = vi.fn();
        const target = createRef<HTMLHeadingElement>();
        render(
            <>
                <h1 ref={target} tabIndex={-1}>
                    Releases
                </h1>
                <Pagination
                    meta={meta()}
                    visit={() => ({ only: ['releases'], onSuccess })}
                    focusTarget={target}
                />
            </>,
        );

        const next = screen.getByRole('link', { name: 'Next page' });
        next.focus();
        fireEvent.click(next);

        expect(onSuccess).toHaveBeenCalledTimes(1);
        expect(screen.getByRole('heading', { name: 'Releases' })).toHaveFocus();
    });

    it('keeps the focus when no target is given', () => {
        const onSuccess = vi.fn();
        render(
            <Pagination
                meta={meta()}
                visit={() => ({ only: ['releases'], onSuccess })}
            />,
        );

        const next = screen.getByRole('link', { name: 'Next page' });
        next.focus();
        fireEvent.click(next);

        expect(onSuccess).toHaveBeenCalledTimes(1);
        expect(next).toHaveFocus();
    });
});
