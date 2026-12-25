import { Fragment } from 'react';

/**
 * A text with the parts between backticks as code. A long name breaks after
 * a dot, a slash or an underscore, so a phone does not cut a word.
 */
export function StepText({ text }: { text: string }) {
    return text.split('`').map((part, index) =>
        index % 2 === 0 ? (
            part
        ) : (
            <code
                key={index}
                className="font-mono text-[0.9em] text-foreground"
            >
                {part.split(/(?<=[./_])/).map((word, position) => (
                    <Fragment key={position}>
                        {position > 0 && <wbr />}
                        {word}
                    </Fragment>
                ))}
            </code>
        ),
    );
}
