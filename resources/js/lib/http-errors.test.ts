import { router } from '@inertiajs/react';
import { toast } from 'sonner';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
    httpErrorMessage,
    NETWORK_ERROR_MESSAGE,
    registerHttpErrors,
    validationErrorMessage,
} from '@/lib/http-errors';

vi.mock('@inertiajs/react', () => ({ router: { on: vi.fn() } }));
vi.mock('sonner', () => ({ toast: { error: vi.fn() } }));

type Listener = (event: CustomEvent) => void;

function fire(name: string, detail: unknown): CustomEvent {
    const call = vi
        .mocked(router.on)
        .mock.calls.find(([eventName]) => eventName === name);
    const event = new CustomEvent(name, { cancelable: true, detail });
    (call?.[1] as unknown as Listener)(event);

    return event;
}

describe('httpErrorMessage', () => {
    it.each([
        [403, 'You do not have access to do this. Ask an admin for access.'],
        [404, 'This item does not exist now. Reload the page.'],
        [419, 'The session expired. Reload the page.'],
        [422, 'Some values are not valid. Correct them, then try again.'],
        [429, 'Too many requests. Wait a minute, then try again.'],
        [500, 'The server had an error. Try again later.'],
        [503, 'The server had an error. Try again later.'],
        [400, 'The request failed. Reload the page, then try again.'],
    ])('gives one sentence for status %i', (status, message) => {
        expect(httpErrorMessage(status)).toBe(message);
    });
});

describe('validationErrorMessage', () => {
    it('shows the first message of the server', () => {
        expect(
            validationErrorMessage({
                in_next_release:
                    'The issue has no release. Resolve it with no release.',
            }),
        ).toBe('The issue has no release. Resolve it with no release.');
    });

    it('falls back to the 422 sentence when the server sends no message', () => {
        expect(validationErrorMessage({})).toBe(httpErrorMessage(422));
    });
});

describe('registerHttpErrors', () => {
    beforeEach(() => {
        vi.mocked(router.on).mockReset();
        vi.mocked(toast.error).mockReset();
        vi.stubEnv('DEV', false);
        registerHttpErrors();
    });

    afterEach(() => {
        vi.unstubAllEnvs();
    });

    it('keeps the debug page of a server error in development', () => {
        vi.stubEnv('DEV', true);

        const event = fire('httpException', {
            response: { status: 500, data: '<html></html>', headers: {} },
        });

        expect(event.defaultPrevented).toBe(false);
        expect(toast.error).not.toHaveBeenCalled();
    });

    it('replaces other error pages with a toast in development', () => {
        vi.stubEnv('DEV', true);

        const event = fire('httpException', {
            response: { status: 403, data: '<html></html>', headers: {} },
        });

        expect(event.defaultPrevented).toBe(true);
        expect(toast.error).toHaveBeenCalledOnce();
    });

    it.each([403, 404, 429, 500])(
        'replaces the error page of status %i with a toast',
        (status) => {
            const event = fire('httpException', {
                response: { status, data: '<html></html>', headers: {} },
            });

            expect(event.defaultPrevented).toBe(true);
            expect(toast.error).toHaveBeenCalledWith(httpErrorMessage(status), {
                id: httpErrorMessage(status),
            });
        },
    );

    it('gives equal toasts one id, so they do not make a pile', () => {
        const ids = () =>
            vi.mocked(toast.error).mock.calls.map(([, options]) => options?.id);

        fire('networkError', { error: new Error('offline') });
        fire('networkError', { error: new Error('offline') });
        fire('httpException', {
            response: { status: 500, data: '', headers: {} },
        });

        expect(ids()[0]).toBeDefined();
        expect(ids()[1]).toBe(ids()[0]);
        expect(ids()[2]).not.toBe(ids()[0]);
    });

    it('offers a reload when the session expired', () => {
        fire('httpException', {
            response: { status: 419, data: '', headers: {} },
        });

        expect(toast.error).toHaveBeenCalledWith(
            'The session expired. Reload the page.',
            expect.objectContaining({
                action: expect.objectContaining({ label: 'Reload page' }),
            }),
        );
    });

    it('shows a toast when the network is offline', () => {
        const event = fire('networkError', { error: new Error('offline') });

        expect(event.defaultPrevented).toBe(true);
        expect(toast.error).toHaveBeenCalledWith(
            'The connection failed. Check the network, then try again.',
            { id: NETWORK_ERROR_MESSAGE },
        );
    });

    it('removes both listeners', () => {
        const off = vi.fn();
        vi.mocked(router.on).mockReset().mockReturnValue(off);

        registerHttpErrors()();

        expect(off).toHaveBeenCalledTimes(2);
    });
});
