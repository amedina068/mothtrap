import { act, fireEvent, render, screen, within } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { SearchInput } from '@/components/issues/list/SearchInput';

const DELAY = 300;

function input(): HTMLInputElement {
    return screen.getByRole('searchbox', {
        name: 'Search errors, users or URLs',
    });
}

function type(text: string): void {
    fireEvent.change(input(), { target: { value: text } });
}

describe('SearchInput', () => {
    beforeEach(() => {
        vi.useFakeTimers();
    });

    afterEach(() => {
        vi.useRealTimers();
    });

    it('shows the search of the URL and explains the culprit', () => {
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value="deadlock"
                onSearch={vi.fn()}
            />,
        );

        expect(input()).toHaveValue('deadlock');
        expect(input()).toHaveAttribute(
            'placeholder',
            'Search errors, users or URLs',
        );
    });

    it('sends the trimmed text once, after the typing stops', () => {
        const onSearch = vi.fn();
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
            />,
        );

        type('dead');
        act(() => vi.advanceTimersByTime(DELAY - 1));
        type('deadlock ');
        act(() => vi.advanceTimersByTime(DELAY - 1));
        expect(onSearch).not.toHaveBeenCalled();

        act(() => vi.advanceTimersByTime(1));
        expect(onSearch).toHaveBeenCalledOnce();
        expect(onSearch).toHaveBeenCalledWith('deadlock');
    });

    it('sends null for an empty or a blank text', () => {
        const onSearch = vi.fn();
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value="deadlock"
                onSearch={onSearch}
            />,
        );

        type('   ');
        act(() => vi.advanceTimersByTime(DELAY));

        expect(onSearch).toHaveBeenCalledWith(null);
    });

    it('keeps the keys typed after a send when the URL catches up', () => {
        const onSearch = vi.fn();
        const { rerender } = render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
            />,
        );

        type('dead');
        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenLastCalledWith('dead');

        // The user types on while the list reloads.
        type('deadlock');
        // The reload ends with the value that the input sent.
        rerender(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value="dead"
                onSearch={onSearch}
            />,
        );

        expect(input()).toHaveValue('deadlock');

        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenLastCalledWith('deadlock');
    });

    it('takes the URL value when it is not the value that the input sent', () => {
        const onSearch = vi.fn();
        const { rerender } = render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
            />,
        );

        type('dead');
        act(() => vi.advanceTimersByTime(DELAY));

        // "Clear the filters" or the Back button changes the URL.
        rerender(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
            />,
        );
        expect(input()).toHaveValue('dead');
        rerender(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value="redis"
                onSearch={onSearch}
            />,
        );

        expect(input()).toHaveValue('redis');
        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenCalledOnce();
    });

    it('sends at once on Enter', () => {
        const onSearch = vi.fn();
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
            />,
        );

        type('redis');
        fireEvent.keyDown(input(), { key: 'Enter' });
        expect(onSearch).toHaveBeenCalledWith('redis');

        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenCalledOnce();
    });

    it('opens a short id on Enter', () => {
        const onSearch = vi.fn();
        const onOpen = vi.fn();
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
                onOpen={onOpen}
            />,
        );

        type(' MOTH-12 ');
        fireEvent.keyDown(input(), { key: 'Enter' });
        expect(onOpen).toHaveBeenCalledWith('MOTH-12');

        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).not.toHaveBeenCalled();
    });

    it('searches a short id after the delay, and opens it on Enter', () => {
        const onSearch = vi.fn();
        const onOpen = vi.fn();
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
                onOpen={onOpen}
            />,
        );

        type('MOTH-12');
        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenCalledWith('MOTH-12');
        expect(onOpen).not.toHaveBeenCalled();

        fireEvent.keyDown(input(), { key: 'Enter' });
        expect(onOpen).toHaveBeenCalledWith('MOTH-12');
        expect(onSearch).toHaveBeenCalledOnce();
    });

    it('sends other text on Enter when it can open a short id', () => {
        const onSearch = vi.fn();
        const onOpen = vi.fn();
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
                onOpen={onOpen}
            />,
        );

        type('redis');
        fireEvent.keyDown(input(), { key: 'Enter' });

        expect(onSearch).toHaveBeenCalledWith('redis');
        expect(onOpen).not.toHaveBeenCalled();
    });

    it('clears the search with a button and keeps the focus in the input', () => {
        const onSearch = vi.fn();
        render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value="redis"
                onSearch={onSearch}
            />,
        );

        fireEvent.click(
            screen.getByRole('button', { name: 'Clear the search' }),
        );

        expect(input()).toHaveValue('');
        expect(input()).toHaveFocus();
        expect(onSearch).toHaveBeenCalledWith(null);
        expect(
            screen.queryByRole('button', { name: 'Clear the search' }),
        ).not.toBeInTheDocument();
    });

    it('sends nothing after it unmounts', () => {
        const onSearch = vi.fn();
        const { unmount } = render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={onSearch}
            />,
        );

        type('dead');
        unmount();
        act(() => vi.advanceTimersByTime(DELAY));

        expect(onSearch).not.toHaveBeenCalled();
    });

    it('calls the newest onSearch when the parent renders during the delay', () => {
        const first = vi.fn();
        const second = vi.fn();
        const { rerender } = render(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={first}
            />,
        );

        type('dead');
        rerender(
            <SearchInput
                onFilter={vi.fn(() => [])}
                value={null}
                onSearch={second}
            />,
        );
        act(() => vi.advanceTimersByTime(DELAY));

        expect(first).not.toHaveBeenCalled();
        expect(second).toHaveBeenCalledWith('dead');
    });

    function field(changes: Partial<ComponentProps<typeof SearchInput>> = {}) {
        const props = {
            value: null,
            onSearch: vi.fn(),
            onFilter: vi.fn(() => []),
            ...changes,
        };
        const view = render(<SearchInput {...props} />);

        return { ...props, ...view };
    }

    function enter(): void {
        fireEvent.keyDown(input(), { key: 'Enter' });
    }

    it.each([
        ['ana@example.com', { user: 'ana@example.com' }],
        ['/checkout', { url: '/checkout' }],
        [
            'shop.example.com/checkout',
            { url: 'https://shop.example.com/checkout' },
        ],
    ])('filters on Enter for %s, with no key', (text, filter) => {
        const { onFilter, onSearch } = field();

        type(text);
        act(() => vi.advanceTimersByTime(DELAY));
        // The titles are not searched for a text that is a filter.
        expect(onSearch).not.toHaveBeenCalled();

        enter();
        expect(onFilter).toHaveBeenCalledWith(expect.objectContaining(filter));
    });

    it('offers to search the titles instead of the filter of a text', () => {
        const onSearchTitles = vi.fn();
        const { rerender, onFilter, onSearch } = field({ onSearchTitles });

        type('ana@example.com');
        enter();
        rerender(
            <SearchInput
                value={null}
                onSearch={onSearch}
                onFilter={onFilter}
                onSearchTitles={onSearchTitles}
                applied={{ user: 'ana@example.com', url: null }}
            />,
        );
        fireEvent.click(
            screen.getByRole('button', {
                name: 'Search the titles for ana@example.com instead',
            }),
        );

        expect(onSearchTitles).toHaveBeenCalledWith({
            filter: 'user',
            text: 'ana@example.com',
            value: 'ana@example.com',
        });
        expect(input()).toHaveValue('ana@example.com');
    });

    it('searches the titles for a number and offers the user', () => {
        const { onFilter, onSearch } = field();

        type('42');
        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenCalledWith('42');

        fireEvent.click(
            screen.getByRole('button', {
                name: 'Show the errors of the user 42',
            }),
        );
        expect(onFilter).toHaveBeenCalledWith(
            expect.objectContaining({ user: '42', query: null }),
        );
    });

    it('does not offer the user of a text that has a key', () => {
        field();

        type('email:ana@example.com');

        expect(
            screen.queryByRole('button', { name: /user email:/ }),
        ).not.toBeInTheDocument();
        expect(screen.getByText('Press Enter to filter.')).toBeInTheDocument();
    });

    it('keeps a filter that the list does not take, with the reason', () => {
        field({
            onFilter: vi.fn(() => [
                { token: 'level:loud', reason: 'The level is one of a, b.' },
            ]),
        });

        type('level:loud');
        enter();

        expect(input()).toHaveValue('level:loud');
        expect(screen.getByRole('alert')).toHaveTextContent(
            'level:loud: The level is one of a, b.',
        );
        expect(input()).toHaveAttribute('autocapitalize', 'off');
    });

    it('shows examples for an empty field, and the arrows move in them', () => {
        const { onSearch, onFilter } = field();

        act(() => input().focus());
        const examples = screen.getByRole('list', { name: 'Search examples' });
        const buttons = within(examples).getAllByRole('button');
        expect(buttons).toHaveLength(3);

        fireEvent.keyDown(input(), { key: 'ArrowDown' });
        expect(buttons[0]).toHaveFocus();
        fireEvent.keyDown(buttons[0], { key: 'ArrowDown' });
        expect(buttons[1]).toHaveFocus();
        fireEvent.keyDown(buttons[1], { key: 'Escape' });
        expect(input()).toHaveFocus();
        expect(
            screen.queryByRole('list', { name: 'Search examples' }),
        ).not.toBeInTheDocument();

        type('x');
        type('');
        fireEvent.click(screen.getByRole('button', { name: /tenant:acme/ }));
        expect(input()).toHaveValue('tenant:acme');
        act(() => vi.advanceTimersByTime(DELAY));
        expect(onFilter).not.toHaveBeenCalled();
        expect(onSearch).not.toHaveBeenCalledWith('tenant:acme');
    });
});
