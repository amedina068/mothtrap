import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { DiscardedNotice } from '@/components/issues/list/DiscardedNotice';

describe('DiscardedNotice', () => {
    it('says how many errors are not in the list, with a link to them', () => {
        const { container } = render(
            <DiscardedNotice
                projectId={7}
                discarded={{ groups: 2, events: 1204 }}
            />,
        );

        expect(container).toHaveTextContent(
            '2 discarded errors are not in this list. Mothtrap counted 1,204 events and did not store them.',
        );
        expect(
            screen.getByRole('link', { name: '2 discarded errors' }),
        ).toHaveAttribute('href', '/projects/7/discarded-groups');
    });

    it('uses the singular for one error and one event', () => {
        const { container } = render(
            <DiscardedNotice
                projectId={7}
                discarded={{ groups: 1, events: 1 }}
            />,
        );

        expect(container).toHaveTextContent(
            '1 discarded error is not in this list. Mothtrap counted 1 event and did not store it.',
        );
    });

    it('says what happens before the first event', () => {
        const { container } = render(
            <DiscardedNotice
                projectId={7}
                discarded={{ groups: 1, events: 0 }}
            />,
        );

        expect(container).toHaveTextContent(
            '1 discarded error is not in this list. Mothtrap counts the next events and does not store them.',
        );
    });

    it('shows nothing with no discarded error', () => {
        const { container } = render(
            <DiscardedNotice projectId={7} discarded={null} />,
        );

        expect(container).toBeEmptyDOMElement();
    });
});
