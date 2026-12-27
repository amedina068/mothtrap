import { Fragment } from 'react';

import { CopyButton } from '@/components/common/CopyButton';
import { BUILD_FOLDER, uploadCommand } from '@/lib/minified';
import type { Frame } from '@/types/issues';

/** The part of the README with the install and the login of the client CLI. */
const CLIENT_CLI_URL =
    'https://github.com/amedina068/mothtrap#client-cli-on-your-computer';

/** The plugin that gives each file a debug ID and uploads the maps of the build. */
const VITE_COMMAND = 'npm install --save-dev @mothtrap/vite';

type MinifiedHintProps = {
    frame: Frame;
    release: string | null;
    projectId: number;
};

function Code({ children }: { children: string }) {
    return <code className="font-mono text-xs">{children}</code>;
}

/** A command with its copy button. */
function Command({ value, label }: { value: string; label: string }) {
    return (
        <div className="flex min-w-0 items-start gap-1 rounded-md bg-background py-0.5 pr-0.5 pl-2.5 ring-1 ring-edge">
            <code className="min-w-0 flex-1 py-1.5 font-mono text-xs break-words text-foreground">
                {value}
            </code>
            <CopyButton value={value} label={label} />
        </div>
    );
}

/** Why some frames are minified when the project has their source maps. */
export function SkippedMapsHint() {
    return (
        <p className="text-sm text-muted-foreground">
            Some frames are minified because this event needs more than 50 MB of
            source maps. Smaller files in the build correct this.
        </p>
    );
}

/**
 * What to do about a frame that points into a minified file. The plugin for
 * Vite is first, because it needs no release and no second command. The
 * command of the client CLI is for the other bundlers. It needs a release.
 */
export function MinifiedHint({ frame, release, projectId }: MinifiedHintProps) {
    const command = uploadCommand(frame, release, projectId);
    const placeholders = command.match(/YOUR_\w+/g) ?? [];

    return (
        <div className="flex min-w-0 flex-col gap-2 text-sm">
            <p className="font-medium text-foreground">
                Minified code. Upload source maps to see the file and line of
                the next events.
            </p>
            <p className="text-muted-foreground">
                With Vite, install the plugin. Then add <Code>mothtrap()</Code>{' '}
                to <Code>plugins</Code> in <Code>vite.config.js</Code>. Each
                build uploads its source maps.
            </p>
            <Command value={VITE_COMMAND} label="Copy the install command" />
            <p className="text-muted-foreground">
                With another bundler, use the{' '}
                <a
                    href={CLIENT_CLI_URL}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="rounded-sm text-foreground underline underline-offset-2 focus-ring"
                >
                    Mothtrap client CLI
                    <span className="sr-only"> (opens GitHub)</span>
                </a>{' '}
                on your computer after each build.
                {!release && (
                    <>
                        {' '}
                        This event has no release, so set <Code>
                            release
                        </Code>{' '}
                        in the SDK first.
                    </>
                )}
            </p>
            <Command value={command} label="Copy the upload command" />
            <p className="text-muted-foreground">
                Replace <Code>{BUILD_FOLDER}</Code> with the folder of your
                build
                {placeholders.map((name) => (
                    <Fragment key={name}>
                        , and <Code>{name}</Code> with your own value
                    </Fragment>
                ))}
                .
            </p>
        </div>
    );
}
