import { describe, expect, it } from 'vitest';

import { asText } from '@/lib/format';
import {
    frameKey,
    frameLocation,
    frameRows,
    groupKey,
    hasVars,
    sourceLabel,
    sourceLines,
    traceText,
} from '@/lib/stack-trace';
import type { ExceptionValue, Frame } from '@/types/issues';

function frame(overrides: Partial<Frame> = {}): Frame {
    return {
        filename: 'vendor/example/Kernel.php',
        abs_path: null,
        module: null,
        function: 'handle',
        lineno: 10,
        colno: null,
        in_app: false,
        pre_context: [],
        context_line: null,
        post_context: [],
        vars: null,
        source_url: null,
        source_ref: null,
        ...overrides,
    };
}

const app = frame({ in_app: true, function: 'store' });

describe('asText', () => {
    it('gives null for no value and text for any other value', () => {
        expect(asText(null)).toBeNull();
        expect(asText(undefined)).toBeNull();
        expect(asText('')).toBeNull();
        expect(asText('a')).toBe('a');
        expect(asText(42)).toBe('42');
        expect(asText({ a: 1 })).toBe('{"a":1}');
    });
});

describe('frameRows', () => {
    it('makes one group for each run of system frames', () => {
        const rows = frameRows([frame(), app, frame(), frame()], false);

        expect(
            rows.map((row) =>
                row.kind === 'frame'
                    ? `frame ${row.index}`
                    : `group ${row.start} of ${row.frames.length}`,
            ),
        ).toEqual(['group 0 of 1', 'frame 1', 'group 2 of 2']);
    });

    it('shows every frame when no frame is in the app', () => {
        const rows = frameRows([frame(), frame()], false);

        expect(rows.map((row) => row.kind)).toEqual(['frame', 'frame']);
    });

    it('shows every frame with all', () => {
        const rows = frameRows([app, frame(), frame()], true);

        expect(rows.map((row) => row.kind)).toEqual([
            'frame',
            'frame',
            'frame',
        ]);
    });
});

describe('frameKey and groupKey', () => {
    it('gives a different key to a frame and a group at the same index', () => {
        expect(frameKey(1, 3)).toBe('1:3');
        expect(groupKey(1, 3)).toBe('1:group:3');
    });
});

describe('sourceLines', () => {
    it('gives no line numbers when the line is not known', () => {
        const lines = sourceLines(
            frame({
                lineno: null,
                pre_context: ['a'],
                context_line: 'b',
                post_context: ['c'],
            }),
        );

        expect(lines).toEqual([
            { number: null, text: 'a', current: false },
            { number: null, text: 'b', current: true },
            { number: null, text: 'c', current: false },
        ]);
    });
});

describe('frameLocation', () => {
    it('adds the line and the column', () => {
        expect(frameLocation(frame({ lineno: 42, colno: 7 }))).toBe(
            'vendor/example/Kernel.php:42:7',
        );
    });

    it('says that the file of an inline script is a page', () => {
        const inline = frame({
            filename: 'https://shop.example.com/cart/12',
            lineno: 262,
            colno: 31,
            inline_script: true,
        });

        expect(frameLocation(inline)).toBe(
            'inline script in https://shop.example.com/cart/12:262:31',
        );
        expect(sourceLabel(inline)).toBe(
            'Source of the inline script, line 262',
        );
    });

    it('falls back to the module, then to <unknown>', () => {
        expect(
            frameLocation(
                frame({ filename: null, module: 'shop.prices', lineno: null }),
            ),
        ).toBe('shop.prices');
        expect(frameLocation(frame({ filename: null, lineno: null }))).toBe(
            '<unknown>',
        );
    });
});

describe('sourceLabel', () => {
    it('names the file basename and the line, not the full path', () => {
        const path = `/srv/${'very-long-folder/'.repeat(12)}InvoiceMailer.php`;

        expect(sourceLabel(frame({ filename: path, lineno: 27 }))).toBe(
            'Source of InvoiceMailer.php, line 27',
        );
        expect(sourceLabel(frame({ filename: 'app.js', lineno: null }))).toBe(
            'Source of app.js',
        );
    });
});

describe('hasVars', () => {
    it('is true only for a frame with local variables', () => {
        expect(hasVars(frame())).toBe(false);
        expect(hasVars(frame({ vars: {} }))).toBe(false);
        expect(hasVars(frame({ vars: { $id: 1 } }))).toBe(true);
    });
});

describe('traceText', () => {
    const exception: ExceptionValue = {
        type: 'RuntimeException',
        value: 'Boom',
        module: null,
        mechanism: null,
        frames: [app],
    };

    it('writes the title and one line for each frame', () => {
        expect(traceText([exception])).toBe(
            'RuntimeException: Boom\n    at store (vendor/example/Kernel.php:10)',
        );
    });

    it('writes the title only for an exception with no frames', () => {
        expect(traceText([{ ...exception, frames: [] }])).toBe(
            'RuntimeException: Boom',
        );
    });

    it('writes the link of each exception as the page shows it', () => {
        const linked = (
            type: string,
            mechanism: Record<string, unknown>,
        ): ExceptionValue => ({
            type,
            value: 'Boom',
            module: null,
            mechanism,
            frames: [],
        });

        expect(
            traceText([
                linked('ExceptionGroup', {
                    type: 'excepthook',
                    exception_id: 0,
                    is_exception_group: true,
                }),
                linked('ValueError', {
                    type: 'chained',
                    source: 'exceptions[0]',
                    exception_id: 1,
                    parent_id: 0,
                }),
                linked('ConnectionError', {
                    type: 'chained',
                    source: '__cause__',
                    exception_id: 2,
                    parent_id: 0,
                }),
                linked('OSError', { type: 'chained' }),
            ]).split('\n\n'),
        ).toEqual([
            'ExceptionGroup: Boom',
            'The exceptions[0] of ExceptionGroup: ValueError: Boom',
            'The __cause__ of ExceptionGroup: ConnectionError: Boom',
            'Caused by: OSError: Boom',
        ]);
    });

    it('names the parent exception when its type is not known', () => {
        expect(
            traceText([
                { ...exception, type: null, mechanism: { exception_id: 0 } },
                {
                    ...exception,
                    frames: [],
                    mechanism: {
                        type: 'chained',
                        source: 'cause',
                        exception_id: 1,
                        parent_id: 0,
                    },
                },
            ]).split('\n\n')[1],
        ).toBe('The cause of the parent exception: RuntimeException: Boom');
    });
});
