/** The attribute on the title link of each row. Its value is the issue id. */
export const ISSUE_LINK_ATTRIBUTE = 'data-issue-link';

function issueLinks(root: ParentNode): HTMLElement[] {
    return Array.from(
        root.querySelectorAll<HTMLElement>(`[${ISSUE_LINK_ATTRIBUTE}]`),
    );
}

/** The id of the issue whose row has the focus, or null. */
export function focusedIssueId(root: ParentNode = document): number | null {
    const active = document.activeElement;
    const link = issueLinks(root).find(
        (item) => item === active || item.closest('tr')?.contains(active),
    );
    const id = Number(link?.getAttribute(ISSUE_LINK_ATTRIBUTE));

    return Number.isInteger(id) && id > 0 ? id : null;
}

/**
 * Moves the focus to the title link of the next (`1`) or previous (`-1`)
 * row. With no focused row, `1` starts at the first row and `-1` at the
 * last. Returns the id of the issue that gets the focus.
 */
export function moveRowFocus(
    step: 1 | -1,
    root: ParentNode = document,
): number | null {
    const links = issueLinks(root);

    if (links.length === 0) {
        return null;
    }

    const current = focusedIssueId(root);
    const index = links.findIndex(
        (link) => Number(link.getAttribute(ISSUE_LINK_ATTRIBUTE)) === current,
    );
    const next =
        index < 0
            ? step === 1
                ? 0
                : links.length - 1
            : Math.min(links.length - 1, Math.max(0, index + step));

    links[next].focus();

    return Number(links[next].getAttribute(ISSUE_LINK_ATTRIBUTE));
}
