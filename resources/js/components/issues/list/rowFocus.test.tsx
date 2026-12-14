import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { freshLabel } from '@/components/issues/list/FreshPill';
import {
    focusedIssueId,
    moveRowFocus,
} from '@/components/issues/list/rowFocus';

function rows(ids: number[]) {
    return render(
        <table>
            <tbody>
                {ids.map((id) => (
                    <tr key={id}>
                        <td>
                            <input
                                type="checkbox"
                                aria-label={`Select ${id}`}
                            />
                        </td>
                        <td>
                            <a href={`/issues/${id}`} data-issue-link={id}>
                                Issue {id}
                            </a>
                        </td>
                    </tr>
                ))}
            </tbody>
        </table>,
    );
}

describe('moveRowFocus', () => {
    it('moves the focus down and up the rows and stops at the ends', () => {
        rows([4, 9, 2]);

        expect(focusedIssueId()).toBeNull();
        expect(moveRowFocus(1)).toBe(4);
        expect(moveRowFocus(1)).toBe(9);
        expect(moveRowFocus(1)).toBe(2);
        expect(moveRowFocus(1)).toBe(2);
        expect(moveRowFocus(-1)).toBe(9);
        expect(document.activeElement).toHaveTextContent('Issue 9');
    });

    it('starts at the last row when it moves up with no focus', () => {
        rows([4, 9]);

        expect(moveRowFocus(-1)).toBe(9);
    });

    it('reads the row of a focused checkbox', () => {
        const { getByLabelText } = rows([4, 9]);

        getByLabelText('Select 9').focus();

        expect(focusedIssueId()).toBe(9);
    });

    it('does nothing with no rows', () => {
        expect(moveRowFocus(1)).toBeNull();
    });
});

describe('freshLabel', () => {
    it('counts the new events and stops at 100+', () => {
        expect(freshLabel(1)).toBe('1 new event. Show it');
        expect(freshLabel(12)).toBe('12 new events. Show them');
        expect(freshLabel(101)).toBe('100+ new events. Show them');
    });
});
