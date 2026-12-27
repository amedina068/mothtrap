import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { SearchInput } from '@/components/issues/list/SearchInput';

const DELAY = 300;

function input(): HTMLInputElement {
    return screen.getByRole('searchbox', {
        name: 'Search the title and the culprit',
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
                onFilter={vi.fn()}
                value="deadlock"
                onSearch={vi.fn()}
            />,
        );

        expect(input()).toHaveValue('deadlock');
        expect(input()).toHaveAttribute(
            'placeholder',
            'Search errors, user:, url: or key:value',
        );
    });

    it('sends the trimmed text once, after the typing stops', () => {
        const onSearch = vi.fn();
        render(
            <SearchInput onFilter={vi.fn()} value={null} onSearch={onSearch} />,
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
                onFilter={vi.fn()}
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
            <SearchInput onFilter={vi.fn()} value={null} onSearch={onSearch} />,
        );

        type('dead');
        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenLastCalledWith('dead');

        // The user types on while the list reloads.
        type('deadlock');
        // The reload ends with the value that the input sent.
        rerender(
            <SearchInput onFilter={vi.fn()} value="dead" onSearch={onSearch} />,
        );

        expect(input()).toHaveValue('deadlock');

        act(() => vi.advanceTimersByTime(DELAY));
        expect(onSearch).toHaveBeenLastCalledWith('deadlock');
    });

    it('takes the URL value when it is not the value that the input sent', () => {
        const onSearch = vi.fn();
        const { rerender } = render(
            <SearchInput onFilter={vi.fn()} value={null} onSearch={onSearch} />,
        );

        type('dead');
        act(() => vi.advanceTimersByTime(DELAY));

        // "Clear the filters" or the Back button changes the URL.
        rerender(
            <SearchInput onFilter={vi.fn()} value={null} onSearch={onSearch} />,
        );
        expect(input()).toHaveValue('dead');
        rerender(
            <SearchInput
                onFilter={vi.fn()}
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
            <SearchInput onFilter={vi.fn()} value={null} onSearch={onSearch} />,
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
                onFilter={vi.fn()}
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
                onFilter={vi.fn()}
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
                onFilter={vi.fn()}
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
                onFilter={vi.fn()}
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
            <SearchInput onFilter={vi.fn()} value={null} onSearch={onSearch} />,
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
            <SearchInput onFilter={vi.fn()} value={null} onSearch={first} />,
        );

        type('dead');
        rerender(
            <SearchInput onFilter={vi.fn()} value={null} onSearch={second} />,
        );
        act(() => vi.advanceTimersByTime(DELAY));

        expect(first).not.toHaveBeenCalled();
        expect(second).toHaveBeenCalledWith('dead');
    });
});
