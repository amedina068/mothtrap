import type * as React from 'react';

/** These parts of a row do their own action on a click. */
const CONTROLS = 'a, button, input, label, select, textarea';

/** An open menu or list closes on the first press outside it. */
const OPEN_LIST = '[role="menu"], [role="listbox"]';

/** The press before the click closed a menu. The click must do no more. */
let closesMenu = false;

/** True for a click on the row itself, not on a control or in a tooltip. */
function isOnRow(event: React.MouseEvent<HTMLElement>): boolean {
    const target = event.target as Element;

    return (
        event.currentTarget.contains(target) &&
        target.closest(CONTROLS) === null
    );
}

/** The browser opens the link in a new tab or a new window. */
function opensNewPage(event: React.MouseEvent): boolean {
    return event.ctrlKey || event.metaKey || event.shiftKey;
}

function isSelectingText(row: HTMLElement): boolean {
    const selection = window.getSelection();

    return (
        selection !== null &&
        !selection.isCollapsed &&
        selection.getRangeAt(0).intersectsNode(row)
    );
}

/**
 * Gives the click to the link, so the browser and Inertia handle it as a
 * click on the link. With Control or Meta, the browser opens a new tab.
 */
function clickLink(
    row: HTMLElement,
    selector: string,
    keys: Pick<MouseEventInit, 'ctrlKey' | 'metaKey' | 'shiftKey'>,
): void {
    row.querySelector(selector)?.dispatchEvent(
        new MouseEvent('click', {
            bubbles: true,
            cancelable: true,
            ...keys,
        }),
    );
}

/**
 * The handlers of a row that opens its link. `selector` finds the link in
 * the row. The link stays the only tab stop for the keyboard and for screen
 * readers.
 *
 * There is no layer of the link over the row (`after:absolute`): a person
 * could not select the text of the row, and a browser that does not position
 * a `tr` would put the layer over the full table.
 */
export function rowLink(selector: string) {
    return {
        onPointerDown: (event: React.PointerEvent<HTMLElement>) => {
            closesMenu =
                event.currentTarget.ownerDocument.querySelector(OPEN_LIST) !==
                null;
        },
        onClick: (event: React.MouseEvent<HTMLElement>) => {
            const { currentTarget: row, ctrlKey, metaKey, shiftKey } = event;

            if (closesMenu) {
                closesMenu = false;
            } else if (
                isOnRow(event) &&
                (opensNewPage(event) || !isSelectingText(row))
            ) {
                clickLink(row, selector, { ctrlKey, metaKey, shiftKey });
            }
        },
        onMouseDown: (event: React.MouseEvent<HTMLElement>) => {
            // The middle button starts the automatic scroll of the browser.
            // A press with Shift, or with Control in Firefox, selects text.
            // A normal press selects text only when the person drags.
            if (
                isOnRow(event) &&
                (event.button === 1 ||
                    (event.button === 0 && opensNewPage(event)))
            ) {
                event.preventDefault();
            }
        },
        onAuxClick: (event: React.MouseEvent<HTMLElement>) => {
            if (event.button === 1 && isOnRow(event)) {
                clickLink(event.currentTarget, selector, {
                    ctrlKey: true,
                    metaKey: true,
                });
            }
        },
    };
}
