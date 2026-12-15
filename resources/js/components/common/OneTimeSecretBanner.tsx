import type { ReactNode, RefObject } from 'react';

import { Banner } from '@/components/common/Banner';
import { CopyField } from '@/components/common/CopyButton';
import { Button } from '@/components/ui/button';

type OneTimeSecretBannerProps = {
    /** What to copy, for example "Copy the signing secret now." */
    title: string;
    /** How to get a new value, for example "Rotate the token." */
    hint: ReactNode;
    /** A verb and an object, for example "Copy the signing secret". */
    copyLabel: string;
    value: string;
    onDone: () => void;
    /**
     * Gets the focus after Done, because Done removes the banner and its
     * own button. Give it `tabIndex={-1}`, for example on the page h1.
     */
    focusAfterDone: RefObject<HTMLElement | null>;
};

/**
 * A new secret from a flash. The server shows it one time, so the banner
 * stays until the user clicks Done.
 */
export function OneTimeSecretBanner({
    title,
    hint,
    copyLabel,
    value,
    onDone,
    focusAfterDone,
}: OneTimeSecretBannerProps) {
    return (
        <Banner
            variant="success"
            title={title}
            action={
                <Button
                    variant="outline"
                    size="sm"
                    onClick={() => {
                        onDone();
                        focusAfterDone.current?.focus();
                    }}
                >
                    Done
                </Button>
            }
        >
            <div className="flex flex-col gap-2">
                <p>rustybar shows it one time. {hint}</p>
                <CopyField value={value} label={copyLabel} />
            </div>
        </Banner>
    );
}
