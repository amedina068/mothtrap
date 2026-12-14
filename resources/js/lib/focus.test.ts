import { afterEach, describe, expect, it, vi } from 'vitest';

import { focusAfterToast } from '@/lib/focus';

function button(parent: HTMLElement, name: string): HTMLButtonElement {
    const element = document.createElement('button');
    element.textContent = name;
    parent.append(element);

    return element;
}

describe('focusAfterToast', () => {
    afterEach(() => document.body.replaceChildren());

    it('blurs a focused element inside the toaster, then focuses the target', () => {
        const toaster = document.createElement('section');
        toaster.setAttribute('data-sonner-toaster', '');
        document.body.append(toaster);
        const undo = button(toaster, 'Undo');
        const target = button(document.body, 'Resolve');
        const blur = vi.spyOn(undo, 'blur');
        undo.focus();

        focusAfterToast(target);

        expect(blur).toHaveBeenCalledOnce();
        expect(document.activeElement).toBe(target);
    });

    it('does not blur a focused element outside the toaster', () => {
        const other = button(document.body, 'Mute');
        const target = button(document.body, 'Resolve');
        const blur = vi.spyOn(other, 'blur');
        other.focus();

        focusAfterToast(target);

        expect(blur).not.toHaveBeenCalled();
        expect(document.activeElement).toBe(target);
    });

    it('does nothing to the focus without a target', () => {
        const other = button(document.body, 'Mute');
        other.focus();

        focusAfterToast(null);

        expect(document.activeElement).toBe(other);
    });
});
