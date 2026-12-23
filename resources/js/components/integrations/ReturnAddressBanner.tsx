import { Banner } from '@/components/common/Banner';

/** Whether the browser is on the address that GitHub sends it back to. */
export function isReturnAddress(returnUrl: string): boolean {
    return new URL(returnUrl).origin === window.location.origin;
}

/**
 * GitHub sends the browser back to APP_URL. The setup keeps its state in the
 * session, and the session cookie belongs to one address. So a setup that
 * starts on another address cannot finish.
 */
export function ReturnAddressBanner({ returnUrl }: { returnUrl: string }) {
    if (isReturnAddress(returnUrl)) {
        return null;
    }

    return (
        <Banner
            variant="warning"
            title="You opened Mothtrap on another address than APP_URL."
        >
            GitHub sends you back to{' '}
            <span className="font-mono break-all">{returnUrl}</span>, and the
            setup cannot finish there from this address. Open{' '}
            <a
                href={`${returnUrl}/integrations`}
                className="rounded-sm underline underline-offset-2 focus-ring"
            >
                the Integrations page on that address
            </a>
            , or set APP_URL to{' '}
            <span className="font-mono break-all">
                {window.location.origin}
            </span>{' '}
            and restart Mothtrap.
        </Banner>
    );
}
