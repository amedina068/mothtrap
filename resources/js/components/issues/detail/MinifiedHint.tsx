import { CopyButton } from '@/components/common/CopyButton';
import { BUILD_FOLDER, uploadCommand } from '@/lib/minified';
import type { Frame } from '@/types/issues';

type MinifiedHintProps = {
    frame: Frame;
    release: string | null;
    projectId: number;
};

/** What to do about a frame that points into a minified file. */
export function MinifiedHint({ frame, release, projectId }: MinifiedHintProps) {
    const command = uploadCommand(frame, release, projectId);

    return (
        <div className="flex min-w-0 flex-col gap-2 text-sm">
            <p className="font-medium text-foreground">
                Minified code. Upload source maps to see the file and line.
            </p>
            <div className="flex min-w-0 items-start gap-1 rounded-md bg-background py-0.5 pr-0.5 pl-2.5 ring-1 ring-edge">
                <code className="min-w-0 flex-1 py-1.5 font-mono text-xs break-words text-foreground">
                    {command}
                </code>
                <CopyButton value={command} label="Copy the command" />
            </div>
            <p className="text-muted-foreground">
                Use the folder of your build in place of{' '}
                <code className="font-mono text-xs">{BUILD_FOLDER}</code>. The
                source maps change the next events, not this event.
            </p>
        </div>
    );
}
