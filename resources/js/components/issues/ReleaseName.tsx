import { CopyButton } from '@/components/common/CopyButton';
import { shortRelease } from '@/lib/release';

/**
 * A release. A full commit id shows 7 characters, with the full value in
 * the tooltip and a button that copies it.
 */
export function ReleaseName({ value }: { value: string }) {
    const text = shortRelease(value);

    return (
        <span className="inline-flex max-w-full min-w-0 items-center">
            <span title={value} className="min-w-0 truncate font-mono">
                {text}
            </span>
            {text !== value && (
                <CopyButton value={value} label="Copy the release" />
            )}
        </span>
    );
}
