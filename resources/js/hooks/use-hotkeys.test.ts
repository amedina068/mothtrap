import { fireEvent, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { Hotkey } from '@/hooks/use-hotkeys';
import { useHotkeys } from '@/hooks/use-hotkeys';

function mount(
    html: string,
    run = vi.fn(),
    enabled = true,
): { run: ReturnType<typeof vi.fn>; unmount: () => void } {
    document.body.innerHTML = html;
    const hotkeys: Hotkey[] = [
        { key: 'j', label: 'Go to the next issue', run },
        { key: '?', label: 'Show the keyboard shortcuts', run },
    ];
    const { unmount } = renderHook(() => useHotkeys(hotkeys, { enabled }));

    return { run, unmount };
}

function press(target: Element, init: KeyboardEventInit = {}): boolean {
    return fireEvent.keyDown(target, { key: 'j', ...init });
}

afterEach(() => {
    document.body.innerHTML = '';
});

describe('useHotkeys', () => {
    it('runs the hotkey when the focus is on the page', () => {
        const { run } = mount('<p>List</p>');

        const notCancelled = press(document.body);

        expect(run).toHaveBeenCalledTimes(1);
        expect(notCancelled).toBe(false);
    });

    it('accepts Shift for a key such as ?', () => {
        const { run } = mount('<p>List</p>');

        press(document.body, { key: '?', shiftKey: true });

        expect(run).toHaveBeenCalledTimes(1);
    });

    it.each([
        ['an input', '<input id="target" />'],
        ['a textarea', '<textarea id="target"></textarea>'],
        ['a select', '<select id="target"><option>a</option></select>'],
        [
            'an editable element',
            '<div contenteditable="true" id="target"></div>',
        ],
        [
            'a dialog',
            '<div role="dialog"><button id="target">Close</button></div>',
        ],
        [
            'an alert dialog',
            '<div role="alertdialog"><button id="target">Cancel</button></div>',
        ],
        [
            'a menu',
            '<div role="menu"><div role="menuitem" tabindex="-1" id="target">Resolve</div></div>',
        ],
        [
            'a listbox',
            '<div role="listbox"><div role="option" id="target">a</div></div>',
        ],
    ])('does not run while %s has the focus', (_name, html) => {
        const { run } = mount(html);

        press(document.getElementById('target')!);

        expect(run).not.toHaveBeenCalled();
    });

    it('does not run while a modal dialog is open', () => {
        const { run } = mount(
            '<p>List</p><div role="dialog" aria-modal="true">Help</div>',
        );

        press(document.body);

        expect(run).not.toHaveBeenCalled();
    });

    it.each([
        ['Control', { ctrlKey: true }],
        ['Meta', { metaKey: true }],
        ['Alt', { altKey: true }],
        ['a held key', { repeat: true }],
        ['a composed key', { isComposing: true }],
    ])('does not run with %s', (_name, init) => {
        const { run } = mount('<p>List</p>');

        press(document.body, init);

        expect(run).not.toHaveBeenCalled();
    });

    it('does not run a key that is not in the list', () => {
        const { run } = mount('<p>List</p>');

        press(document.body, { key: 'x' });

        expect(run).not.toHaveBeenCalled();
    });

    it('does not run when it is turned off or after unmount', () => {
        const off = mount('<p>List</p>', vi.fn(), false);
        press(document.body);
        expect(off.run).not.toHaveBeenCalled();
        off.unmount();

        const on = mount('<p>List</p>');
        on.unmount();
        press(document.body);
        expect(on.run).not.toHaveBeenCalled();
    });

    it('runs the newest handler after a render', () => {
        const first = vi.fn();
        const second = vi.fn();
        const { rerender } = renderHook(
            ({ run }) => useHotkeys([{ key: 'j', label: 'Next', run }]),
            { initialProps: { run: first } },
        );

        rerender({ run: second });
        press(document.body);

        expect(first).not.toHaveBeenCalled();
        expect(second).toHaveBeenCalledTimes(1);
    });
});
