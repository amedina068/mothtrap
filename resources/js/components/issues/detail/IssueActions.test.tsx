import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { IssueActions } from '@/components/issues/detail/IssueActions';
import type { IssueSummary } from '@/types/issues';

// An assign request runs. `processing()` with no key is true.
vi.mock('@/hooks/use-mutation', () => ({
    useMutation: () => ({
        processing: (key?: string) => key === undefined || key === 'assign',
        changeIssueState: vi.fn(),
    }),
}));

const issue = {
    id: 7,
    project_id: 2,
    status: 'unresolved',
    last_release: null,
    assignee: null,
} as unknown as IssueSummary;

describe('IssueActions', () => {
    it('disables the status controls while an assign request runs', () => {
        render(<IssueActions issue={issue} members={[]} canUpdate />);

        for (const name of ['Resolve', 'More resolve options', 'Mute']) {
            expect(screen.getByRole('button', { name })).toBeDisabled();
        }
        expect(screen.getByRole('button', { name: 'Assign' })).toHaveAttribute(
            'aria-busy',
            'true',
        );
    });
});
