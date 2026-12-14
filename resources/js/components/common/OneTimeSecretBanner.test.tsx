import { fireEvent, render, screen } from '@testing-library/react';
import { createRef } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { OneTimeSecretBanner } from '@/components/common/OneTimeSecretBanner';

describe('OneTimeSecretBanner', () => {
    it('shows the title, the hint and the value with its copy button', () => {
        render(
            <OneTimeSecretBanner
                title="Copy the signing secret now."
                hint="To get a new secret, edit the channel."
                copyLabel="Copy the signing secret"
                value="whsec_example"
                onDone={() => {}}
                focusAfterDone={createRef()}
            />,
        );

        const [banner] = screen.getAllByRole('status');
        expect(banner).toHaveTextContent('Copy the signing secret now.');
        expect(banner).toHaveTextContent(
            'rustybar shows it one time. To get a new secret, edit the channel.',
        );
        expect(banner).toHaveTextContent('whsec_example');
        expect(
            screen.getByRole('button', { name: 'Copy the signing secret' }),
        ).toBeInTheDocument();
    });

    it('calls onDone and moves the focus to the target', () => {
        const onDone = vi.fn();
        const target = createRef<HTMLHeadingElement>();
        render(
            <>
                <h1 ref={target} tabIndex={-1}>
                    Keys
                </h1>
                <OneTimeSecretBanner
                    title="Copy the server token now."
                    hint="To get a new value, rotate the token."
                    copyLabel="Copy the server token"
                    value="token-example"
                    onDone={onDone}
                    focusAfterDone={target}
                />
            </>,
        );

        fireEvent.click(screen.getByRole('button', { name: 'Done' }));

        expect(onDone).toHaveBeenCalledOnce();
        expect(target.current).toHaveFocus();
    });
});
