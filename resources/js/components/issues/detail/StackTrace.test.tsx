import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { StackTrace } from '@/components/issues/detail/StackTrace';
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

/** The seed of the e2e test: 1 in-app frame, then 12 system frames. */
function twelveSystemFrames(): ExceptionValue {
    return {
        type: 'RuntimeException',
        value: 'trace with 12 system frames',
        module: null,
        mechanism: null,
        frames: [
            frame({
                filename: 'app/Http/Controllers/CheckoutController.php',
                function: 'store',
                lineno: 42,
                in_app: true,
            }),
            ...Array.from({ length: 12 }, (_, n) =>
                frame({
                    filename: `vendor/example/framework/src/Layer${n + 1}.php`,
                    function: `handle${n + 1}`,
                    lineno: 11 + n,
                }),
            ),
        ],
    };
}

afterEach(() => {
    vi.restoreAllMocks();
    // jsdom has no clipboard. Remove the stub of the copy test.
    Reflect.deleteProperty(navigator, 'clipboard');
});

/** A JavaScript exception that the worker mapped to its original code. */
function symbolicated(): ExceptionValue {
    const url = 'https://shop.example.com/build/assets/app-3f9c2a1b.js';

    return {
        type: 'Error',
        value: 'Card declined for order 7',
        module: null,
        mechanism: null,
        frames: [
            frame({
                filename: 'src/checkout.js',
                abs_path: url,
                function: 'chargeCard',
                lineno: 3,
                in_app: true,
            }),
        ],
        raw_frames: [
            frame({
                filename: url,
                abs_path: url,
                function: 'e',
                lineno: 1,
                colno: 48,
                in_app: true,
            }),
        ],
    };
}

describe('StackTrace', () => {
    it('shows the original frames, and the minified frames on request', () => {
        render(<StackTrace exceptions={[symbolicated()]} />);

        expect(screen.getByText('chargeCard')).toBeInTheDocument();
        expect(screen.queryByText('e')).not.toBeInTheDocument();

        const toggle = screen.getByRole('button', {
            name: 'Show minified frames',
        });

        fireEvent.click(toggle);
        expect(toggle).toHaveAccessibleName('Show original frames');
        expect(screen.getByText('e')).toBeInTheDocument();
        expect(screen.queryByText('chargeCard')).not.toBeInTheDocument();
    });

    it('names the plugin for Vite first, then the upload command', () => {
        const raw = symbolicated();
        const minified = { ...raw, frames: raw.raw_frames!, raw_frames: null };
        const { rerender } = render(
            <StackTrace
                exceptions={[minified]}
                release="shop@2.4.0"
                projectId={3}
            />,
        );

        const plugin = screen.getByText(
            'npm install --save-dev @mothtrap/vite',
        );
        const upload = screen.getByText(
            'mothtrap sourcemaps upload public/build/assets --release "shop@2.4.0" --url-prefix "~/build/assets/" --project 3',
        );
        expect(
            plugin.compareDocumentPosition(upload) &
                Node.DOCUMENT_POSITION_FOLLOWING,
        ).toBeTruthy();
        expect(document.body).toHaveTextContent(
            'With Vite, install the plugin. Then add mothtrap() to plugins in vite.config.js. Each build uploads its source maps.',
        );
        expect(document.body).not.toHaveTextContent(/has no release/);
        expect(
            screen.getByRole('link', { name: /^Mothtrap client CLI/ }),
        ).toHaveAttribute(
            'href',
            'https://github.com/amedina068/mothtrap#client-cli-on-your-computer',
        );
        expect(
            screen.getByRole('button', { name: 'Copy the install command' }),
        ).toBeInTheDocument();
        expect(
            screen.getByRole('button', { name: 'Copy the upload command' }),
        ).toBeInTheDocument();

        // A mapped source has no hint, also when the minified frames show.
        rerender(<div />);
        rerender(<StackTrace exceptions={[raw]} projectId={3} />);
        fireEvent.click(
            screen.getByRole('button', { name: 'Show minified frames' }),
        );
        expect(screen.queryByText(/^Minified code/)).not.toBeInTheDocument();
    });

    it('says why some frames are minified when the project has their maps', () => {
        const exception = symbolicated();
        exception.frames.push(
            frame({
                filename:
                    'https://shop.example.com/build/assets/old-3f9c2a1b.js',
                colno: 4000,
                in_app: true,
                source_map_skipped: true,
            }),
        );
        const { rerender } = render(
            <StackTrace exceptions={[exception]} projectId={7} />,
        );
        expect(
            screen.getByText(/more than 50 MB of source maps/),
        ).toBeVisible();

        // With no map at all, the page does not tell the person to upload maps.
        rerender(
            <StackTrace
                exceptions={[
                    {
                        ...exception,
                        frames: exception.frames.slice(1),
                        raw_frames: null,
                    },
                ]}
                projectId={7}
            />,
        );
        expect(
            screen.getByText(/more than 50 MB of source maps/),
        ).toBeVisible();
        expect(screen.queryByText(/@mothtrap\/vite/)).toBeNull();
    });

    it('has no upload hint for a frame that is not code of the app', () => {
        const url = 'https://shop.example.com/build/index-CaiVHSlR.js';
        const minified = (in_app: boolean): ExceptionValue => ({
            ...symbolicated(),
            frames: [
                frame({
                    filename: url,
                    function: null,
                    lineno: 1,
                    colno: 2417,
                    in_app,
                }),
            ],
            raw_frames: null,
        });
        const { rerender } = render(
            <StackTrace exceptions={[minified(false)]} projectId={3} />,
        );

        expect(screen.queryByText(/@mothtrap\/vite/)).toBeNull();
        expect(document.body).toHaveTextContent('index-CaiVHSlR.js');

        rerender(<StackTrace exceptions={[minified(true)]} projectId={3} />);
        expect(screen.getByText(/@mothtrap\/vite/)).toBeInTheDocument();
    });

    it('shows the hint in a cause when the raised exception has no frames', () => {
        const minified: ExceptionValue = {
            ...symbolicated(),
            frames: [
                frame({
                    filename:
                        'https://shop.example.com/build/index-CaiVHSlR.js',
                    function: null,
                    lineno: 1,
                    colno: 2417,
                    in_app: true,
                }),
            ],
            raw_frames: null,
        };
        const raised = { ...symbolicated(), frames: [], raw_frames: null };
        render(<StackTrace exceptions={[raised, minified]} projectId={3} />);

        expect(screen.getByText(/@mothtrap\/vite/)).toBeInTheDocument();
    });

    it('says that only the upload command needs a release', () => {
        const raw = symbolicated();
        const minified = { ...raw, frames: raw.raw_frames!, raw_frames: null };
        render(<StackTrace exceptions={[minified]} projectId={3} />);

        expect(document.body).toHaveTextContent(
            'With another bundler, use the Mothtrap client CLI (opens GitHub) on your computer after each build. This event has no release, so set release in the SDK first.',
        );
        expect(
            screen.getByText(/--release "YOUR_RELEASE"/),
        ).toBeInTheDocument();
        expect(
            screen.getByText('npm install --save-dev @mothtrap/vite'),
        ).toBeInTheDocument();
    });

    it('wraps the error line only, and not a very long line', () => {
        const long = `$x = '${'a'.repeat(600)}';`;
        const withCode = (context_line: string) => ({
            ...twelveSystemFrames(),
            frames: [
                frame({
                    lineno: 42,
                    pre_context: ['    $order = $this->orders->find($id);'],
                    context_line,
                }),
            ],
        });
        const { rerender } = render(
            <StackTrace
                exceptions={[
                    withCode('    return $this->gateway->pay($a, $b);'),
                ]}
            />,
        );
        const error = () =>
            screen.getByText('Error line:').parentElement as HTMLElement;

        expect(error()).toHaveClass('whitespace-pre-wrap');
        // The text stays exact, so a copy of the line has no new space.
        expect(error().textContent).toBe(
            'Error line:     return $this->gateway->pay($a, $b);',
        );
        expect(
            screen.getByText('$order = $this->orders->find($id);'),
        ).toHaveClass('whitespace-pre');

        rerender(<StackTrace exceptions={[withCode(long)]} />);
        expect(error()).toHaveClass('whitespace-pre');
    });

    it('says that an exception has no frames', () => {
        render(
            <StackTrace
                exceptions={[{ ...twelveSystemFrames(), frames: [] }]}
            />,
        );

        expect(
            screen.getByText('The SDK sent no frames for this exception.'),
        ).toBeInTheDocument();
    });

    it('has no minified toggle for an event with no source map', () => {
        render(<StackTrace exceptions={[twelveSystemFrames()]} />);

        expect(
            screen.queryByRole('button', { name: 'Show minified frames' }),
        ).not.toBeInTheDocument();
    });

    it('collapses the system frames into one button with the count', () => {
        render(<StackTrace exceptions={[twelveSystemFrames()]} />);

        expect(screen.getByText('store')).toBeInTheDocument();
        expect(screen.queryByText('handle1')).not.toBeInTheDocument();

        const group = screen.getByRole('button', {
            name: 'Show 12 system frames',
        });
        expect(group).toHaveAttribute('aria-expanded', 'false');

        fireEvent.click(group);
        expect(group).toHaveAttribute('aria-expanded', 'true');
        expect(group).toHaveAccessibleName('Hide 12 system frames');
        expect(screen.getByText('handle12')).toBeInTheDocument();
    });

    it('shows every frame with "All frames"', () => {
        render(<StackTrace exceptions={[twelveSystemFrames()]} />);

        const frames = screen.getByRole('group', { name: 'Frames' });
        const all = within(frames).getByRole('button', { name: 'All frames' });
        expect(all).toHaveAttribute('aria-pressed', 'false');

        fireEvent.click(all);
        expect(all).toHaveAttribute('aria-pressed', 'true');
        expect(screen.getByText('handle1')).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: /system frames/ }),
        ).not.toBeInTheDocument();
    });

    it('copies the plain trace text', async () => {
        const writeText = vi.fn().mockResolvedValue(undefined);
        Object.defineProperty(navigator, 'clipboard', {
            value: { writeText },
            configurable: true,
        });
        const cause: ExceptionValue = {
            type: 'PDOException',
            value: 'Deadlock',
            module: null,
            mechanism: null,
            frames: [frame({ function: null, filename: null, module: 'db' })],
        };
        render(<StackTrace exceptions={[twelveSystemFrames(), cause]} />);

        await act(async () => {
            fireEvent.click(
                screen.getByRole('button', { name: 'Copy the trace' }),
            );
        });

        const text = writeText.mock.calls[0][0] as string;
        expect(text.split('\n').slice(0, 3)).toEqual([
            'RuntimeException: trace with 12 system frames',
            '    at store (app/Http/Controllers/CheckoutController.php:42)',
            '    at handle1 (vendor/example/framework/src/Layer1.php:11)',
        ]);
        expect(text).toContain(
            '\n\nCaused by: PDOException: Deadlock\n    at anonymous function (db:10)',
        );
    });

    it('explains Handled and Unhandled in a tooltip', async () => {
        const unhandled = {
            ...twelveSystemFrames(),
            mechanism: { type: 'generic', handled: false },
        };
        const handled = {
            ...twelveSystemFrames(),
            mechanism: { type: 'generic', handled: true },
        };
        render(<StackTrace exceptions={[unhandled, handled]} />);

        fireEvent.focus(screen.getByText('Unhandled'));
        expect(await screen.findByRole('tooltip')).toHaveTextContent(
            'The app did not catch this error. It can stop a request or a job.',
        );
        fireEvent.blur(screen.getByText('Unhandled'));
        fireEvent.focus(screen.getByText('Handled'));
        expect(await screen.findByRole('tooltip')).toHaveTextContent(
            'The app caught this error and reported it.',
        );
    });

    it('shows the source of a linked exception and marks a group', () => {
        const exception = (
            type: string,
            mechanism: Record<string, unknown>,
        ): ExceptionValue => ({
            type,
            value: null,
            module: null,
            mechanism,
            frames: [],
        });
        render(
            <StackTrace
                exceptions={[
                    exception('ExceptionGroup', {
                        type: 'excepthook',
                        exception_id: 0,
                        is_exception_group: true,
                    }),
                    exception('ValueError', {
                        type: 'chained',
                        source: 'exceptions[0]',
                        exception_id: 1,
                        parent_id: 0,
                    }),
                    exception('ConnectionError', {
                        type: 'chained',
                        source: '__cause__',
                        exception_id: 2,
                        parent_id: 0,
                    }),
                    exception('OSError', { type: 'chained' }),
                ]}
            />,
        );

        expect(screen.getAllByText('Exception group')).toHaveLength(1);
        expect(
            screen.getByText(
                (_, node) =>
                    node?.tagName === 'P' &&
                    node.textContent === 'The exceptions[0] of ExceptionGroup:',
            ),
        ).toBeInTheDocument();
        expect(
            screen.getByText(
                (_, node) =>
                    node?.tagName === 'P' &&
                    node.textContent === 'The __cause__ of ExceptionGroup:',
            ),
        ).toBeInTheDocument();
        expect(
            screen.getByText('The exception above was caused by:'),
        ).toBeInTheDocument();
    });

    it('shows one sentence for an event with no trace', () => {
        render(<StackTrace exceptions={[]} />);

        expect(
            screen.getByText('This event has no stack trace.'),
        ).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Copy the trace' }),
        ).not.toBeInTheDocument();
    });

    it('opens the newest app frame with a focusable source area', () => {
        const exception: ExceptionValue = {
            ...twelveSystemFrames(),
            frames: [
                frame({
                    filename: 'app/Jobs/Sync.php',
                    function: 'run',
                    lineno: 42,
                    in_app: true,
                    pre_context: ['$a = 1;'],
                    context_line: 'throw new RuntimeException();',
                    post_context: ['}'],
                    vars: { $order: 1042 },
                }),
            ],
        };
        render(<StackTrace exceptions={[exception]} />);

        const toggle = screen.getByRole('button', {
            name: 'run app/Jobs/Sync.php:42 App',
        });
        expect(toggle).toHaveAttribute('aria-expanded', 'true');

        const source = screen.getByRole('figure', {
            name: 'Source of Sync.php, line 42',
        });
        expect(source).toHaveAttribute('tabindex', '0');
        expect(source).toHaveTextContent('41$a = 1;');
        expect(source).toHaveTextContent(
            '42Error line: throw new RuntimeException();',
        );
        expect(screen.getByText('$order')).toBeInTheDocument();

        fireEvent.click(toggle);
        expect(toggle).toHaveAttribute('aria-expanded', 'false');
        expect(screen.queryByRole('figure')).not.toBeInTheDocument();
    });

    it('links an app frame to its file on GitHub', () => {
        const url =
            'https://github.com/acme/shop/blob/0123456789abcdef0123456789abcdef01234567/app/Services/Payments.php#L44';
        const exception: ExceptionValue = {
            ...twelveSystemFrames(),
            frames: [
                frame({
                    filename: 'app/Services/Payments.php',
                    function: 'charge',
                    lineno: 44,
                    in_app: true,
                    source_url: url,
                    source_ref: 'commit',
                }),
                frame({
                    filename: 'app/Jobs/Sync.php',
                    function: 'run',
                    lineno: 9,
                    in_app: true,
                }),
            ],
        };
        render(<StackTrace exceptions={[exception]} />);

        const link = screen.getByRole('link', {
            name: 'Open app/Services/Payments.php line 44 on GitHub',
        });
        expect(link).toHaveAttribute('href', url);
        expect(link).toHaveAttribute('target', '_blank');
        expect(link).toHaveAttribute('rel', 'noopener noreferrer');
        expect(link).not.toHaveAccessibleDescription();
        expect(screen.getAllByRole('link')).toHaveLength(1);
    });

    it('explains a branch link', () => {
        const exception: ExceptionValue = {
            ...twelveSystemFrames(),
            frames: [
                frame({
                    filename: 'app/Jobs/Sync.php',
                    lineno: 9,
                    in_app: true,
                    source_url:
                        'https://github.com/acme/shop/blob/main/app/Jobs/Sync.php#L9',
                    source_ref: 'branch',
                }),
            ],
        };
        render(<StackTrace exceptions={[exception]} />);

        const link = screen.getByRole('link', {
            name: 'Open app/Jobs/Sync.php line 9 on GitHub',
        });
        expect(link).toHaveTextContent('Branch');
        expect(link).toHaveAccessibleDescription(
            'This link opens the default branch, not the commit of the release. The line can be different.',
        );
    });

    it('shows no link for a URL that is not https', () => {
        const exception: ExceptionValue = {
            ...twelveSystemFrames(),
            frames: [
                frame({
                    filename: 'app/Jobs/Sync.php',
                    in_app: true,
                    source_url: 'javascript:alert(1)',
                    source_ref: 'commit',
                }),
                frame({
                    filename: 'app/Jobs/Other.php',
                    in_app: true,
                    source_url: 'http://github.com/acme/shop/blob/main/x.php',
                    source_ref: 'commit',
                }),
            ],
        };
        render(<StackTrace exceptions={[exception]} />);

        expect(screen.queryByRole('link')).not.toBeInTheDocument();
    });

    it('renders frame data as text, also when it is not a string', () => {
        const exception = {
            ...twelveSystemFrames(),
            type: '<img src=x onerror=alert(1)>',
            frames: [
                frame({
                    in_app: true,
                    function: { name: 'object' } as unknown as string,
                    filename: '<b>bold</b>',
                }),
            ],
        };
        const { container } = render(<StackTrace exceptions={[exception]} />);

        expect(container.querySelector('img, b')).toBeNull();
        expect(
            screen.getByText('<img src=x onerror=alert(1)>'),
        ).toBeInTheDocument();
        expect(screen.getByText('{"name":"object"}')).toBeInTheDocument();
    });
});
