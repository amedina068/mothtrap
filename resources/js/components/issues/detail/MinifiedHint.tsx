import { Fragment } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { BUILD_FOLDER, uploadCommand } from '@/lib/minified';
import type { Frame } from '@/types/issues';

/** The part of the README with the install and the login of the client CLI. */
const CLIENT_CLI_URL =
    'https://github.com/amedina068/mothtrap#client-cli-on-your-computer';

type MinifiedHintProps = {
    frame: Frame;
    release: string | null;
    projectId: number;
};

function Code({ children }: { children: string }) {
    return <code className="font-mono text-xs">{children}</code>;
}

/**
 * What to do about a frame that points into a minified file. The server
 * finds the source maps by the release, so an event with no release needs a
 * release first.
 */
export function MinifiedHint({ frame, release, projectId }: MinifiedHintProps) {
    const command = uploadCommand(frame, release, projectId);
    const placeholders = command.match(/YOUR_\w+/g) ?? [];

    return (
        <div className="flex min-w-0 flex-col gap-2 text-sm">
            <p className="font-medium text-foreground">
                {release ? (
                    'Minified code. Upload source maps to see the file and line.'
                ) : (
                    <>
                        Minified code. This event has no release, so source maps
                        cannot apply to it. Set <Code>release</Code> in the SDK,
                        then upload the maps.
                    </>
                )}
            </p>
            <div className="flex min-w-0 items-start gap-1 rounded-md bg-background py-0.5 pr-0.5 pl-2.5 ring-1 ring-edge">
                <code className="min-w-0 flex-1 py-1.5 font-mono text-xs break-words text-foreground">
                    {command}
                </code>
                <CopyButton value={command} label="Copy the command" />
            </div>
            <p className="text-muted-foreground">
                Needs the{' '}
                <a
                    href={CLIENT_CLI_URL}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="rounded-sm text-foreground underline underline-offset-2 focus-ring"
                >
                    Mothtrap client CLI
                    <span className="sr-only"> (opens GitHub)</span>
                </a>{' '}
                on your computer, not the <Code>mothtrap</Code> command of the
                server.
            </p>
            <p className="text-muted-foreground">
                Replace <Code>{BUILD_FOLDER}</Code> with the folder of your
                build
                {placeholders.map((name) => (
                    <Fragment key={name}>
                        , and <Code>{name}</Code> with your own value
                    </Fragment>
                ))}
                . The source maps change the next events, not this event.
            </p>
        </div>
    );
}
