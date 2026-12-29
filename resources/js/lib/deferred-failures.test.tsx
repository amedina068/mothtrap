import {
    HttpNetworkError,
    http,
    type HttpRequestConfig,
    type HttpResponse,
    type Page,
    type SharedPageProps,
} from '@inertiajs/core';
import { Deferred, createInertiaApp, router } from '@inertiajs/react';
import { act, fireEvent, screen } from '@testing-library/react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

import { watchDeferredFailures } from '@/lib/deferred-failures';

// These tests use the real Inertia. The page object has `rescuedProps`, but
// the type of `router.replace` does not, so an upgrade of Inertia can break
// this contract with no type error.

type Handler = (names: string[]) => Promise<HttpResponse>;

const requests: string[][] = [];

const offline: Handler = () =>
    Promise.reject(new HttpNetworkError('Network error', '/stats'));

/** The answer after an upgrade of Mothtrap: the page has old assets. */
const upgraded: Handler = async () => ({
    status: 409,
    headers: {
        'x-inertia-location': 'http://localhost:3000/stats',
        'x-inertia-version': '2',
    },
    data: '',
});

let handle: Handler = offline;

function answer(props: Record<string, unknown>): HttpResponse {
    return {
        status: 200,
        headers: { 'x-inertia': 'true' },
        data: JSON.stringify({
            ...page(),
            deferredProps: undefined,
            props: { ...page().props, ...props },
        }),
    };
}

function page(component = 'Stats', url = '/stats') {
    return {
        component,
        url,
        version: '1',
        props: { errors: {}, name: 'Checkout' },
        deferredProps: { default: ['counts'], slow: ['members'] },
        rescuedProps: [],
        flash: {},
        rememberedState: {},
    } as unknown as Page<SharedPageProps>;
}

function Slot({ name }: { name: string }) {
    return (
        <Deferred
            data={name}
            fallback={<p>Loading {name}</p>}
            rescue={
                <button onClick={() => router.reload({ only: [name] })}>
                    Load {name} again
                </button>
            }
        >
            <p>Loaded {name}</p>
        </Deferred>
    );
}

function Stats({ name }: { name: string }) {
    return (
        <>
            <h1>{name}</h1>
            <Slot name="counts" />
            <Slot name="members" />
        </>
    );
}

/** Opens the page again. Inertia starts only one time in a process. */
async function open(next: Handler): Promise<void> {
    handle = next;
    requests.length = 0;
    await act(async () => {
        router.visit('/stats');
        await settle();
    });
}

async function settle(): Promise<void> {
    await new Promise((resolve) => setTimeout(resolve, 20));
}

beforeAll(async () => {
    document.body.innerHTML = '<div id="app"></div>';
    vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    // The toasts of http-errors.ts are not in this test.
    router.on('networkError', (event) => event.preventDefault());
    router.on('httpException', (event) => event.preventDefault());
    watchDeferredFailures();
    http.setClient({
        request: async ({ headers }: HttpRequestConfig) => {
            const partial = headers?.['X-Inertia-Partial-Data'];

            if (partial === undefined) {
                return {
                    status: 200,
                    headers: { 'x-inertia': 'true' },
                    data: JSON.stringify(page()),
                };
            }

            const names = String(partial).split(',');
            requests.push(names);

            return handle(names);
        },
    });

    await act(async () => {
        await createInertiaApp({
            page: page('Start', '/'),
            resolve: (name) => (name === 'Stats' ? Stats : () => null),
            progress: false,
            setup: ({ el, App, props }) => {
                if (el) {
                    createRoot(el).render(<App {...props} />);
                }
            },
        });
        await settle();
    });
});

function watchReload() {
    const reload = vi.fn();
    const { href } = window.location;
    vi.stubGlobal('location', {
        ...window.location,
        toString: () => href,
        reload,
    });

    return reload;
}

afterEach(() => {
    vi.unstubAllGlobals();
});

describe('watchDeferredFailures', () => {
    it('shows the rescue content of each prop when the network fails', async () => {
        await open(offline);

        expect(
            await screen.findByRole('button', { name: 'Load counts again' }),
        ).toBeInTheDocument();
        expect(
            await screen.findByRole('button', { name: 'Load members again' }),
        ).toBeInTheDocument();
        expect(screen.queryByText(/^Loading/)).not.toBeInTheDocument();
        expect(
            screen.getByRole('heading', { name: 'Checkout' }),
        ).toBeInTheDocument();
    });

    it('shows the rescue content when a proxy answers with an error page', async () => {
        await open(async () => ({ status: 502, headers: {}, data: 'Bad' }));

        expect(
            await screen.findByRole('button', { name: 'Load counts again' }),
        ).toBeInTheDocument();
    });

    it('keeps the part that loaded, and the retry loads the missing part only', async () => {
        let online = false;
        await open(async (names) =>
            names.includes('members') || online
                ? answer({ [names[0]]: ['value'] })
                : offline(names),
        );

        const retry = await screen.findByRole('button', {
            name: 'Load counts again',
        });
        expect(screen.getByText('Loaded members')).toBeInTheDocument();

        online = true;
        requests.length = 0;
        fireEvent.click(retry);

        expect(await screen.findByText('Loaded counts')).toBeInTheDocument();
        expect(requests).toEqual([['counts']]);
        expect(screen.getByText('Loaded members')).toBeInTheDocument();
    });

    it('keeps the rescue content when the retry fails', async () => {
        await open(offline);
        fireEvent.click(
            await screen.findByRole('button', { name: 'Load counts again' }),
        );
        await act(settle);

        expect(
            screen.getByRole('button', { name: 'Load counts again' }),
        ).toBeInTheDocument();
    });

    it('waits for the other requests, so no loaded value goes away', async () => {
        let finish: () => void = () => {};
        const held = new Promise<void>((resolve) => (finish = resolve));
        await open(async (names) => {
            if (names.includes('counts')) {
                return offline(names);
            }

            await held;

            return answer({ members: ['value'] });
        });
        expect(screen.getByText('Loading members')).toBeInTheDocument();

        await act(async () => finish());

        expect(await screen.findByText('Loaded members')).toBeInTheDocument();
        expect(
            await screen.findByRole('button', { name: 'Load counts again' }),
        ).toBeInTheDocument();
    });

    it('does not touch a prop that a normal reload did not load', async () => {
        let online = true;
        await open(async (names) =>
            online ? answer({ [names[0]]: ['value'] }) : offline(names),
        );
        expect(await screen.findByText('Loaded counts')).toBeInTheDocument();

        online = false;
        await act(async () => {
            router.reload({ only: ['counts'] });
            await settle();
        });

        expect(screen.getByText('Loaded counts')).toBeInTheDocument();
    });

    it('loads the page again when a retry finds a new version of the app', async () => {
        await open(offline);
        const retry = await screen.findByRole('button', {
            name: 'Load counts again',
        });
        const reload = watchReload();

        handle = upgraded;
        fireEvent.click(retry);
        await act(settle);

        expect(reload).toHaveBeenCalledOnce();
    });

    it('does not load the page again for a request that is not a retry', async () => {
        await open(offline);
        await screen.findByRole('button', { name: 'Load counts again' });
        const reload = watchReload();

        // For example the live poll, while a person types a comment.
        handle = upgraded;
        await act(async () => {
            router.reload({ only: ['fresh'] });
            await settle();
        });

        expect(reload).not.toHaveBeenCalled();

        // A retry that ended does not count for the next poll.
        handle = offline;
        fireEvent.click(
            screen.getByRole('button', { name: 'Load counts again' }),
        );
        await act(settle);
        handle = upgraded;
        await act(async () => {
            router.reload({ only: ['fresh'] });
            await settle();
        });

        expect(reload).not.toHaveBeenCalled();
    });

    it('offers the retry when the first load finds a new version of the app', async () => {
        const reload = watchReload();
        await open(upgraded);

        expect(
            await screen.findByRole('button', { name: 'Load counts again' }),
        ).toBeInTheDocument();
        expect(reload).not.toHaveBeenCalled();
    });

    it('keeps the value of a newer request when an older one fails', async () => {
        let failOld: () => void = () => {};
        let first = true;
        await open(async (names) => {
            if (names.includes('counts') && first) {
                first = false;

                return new Promise((_, reject) => {
                    failOld = () =>
                        reject(new HttpNetworkError('Network error', '/stats'));
                });
            }

            return answer({ [names[0]]: ['value'] });
        });
        await act(async () => {
            router.reload({ only: ['counts'] });
            await settle();
        });
        expect(screen.getByText('Loaded counts')).toBeInTheDocument();

        await act(async () => {
            failOld();
            await settle();
        });

        expect(screen.getByText('Loaded counts')).toBeInTheDocument();
        expect(
            screen.queryByRole('button', { name: 'Load counts again' }),
        ).not.toBeInTheDocument();
    });
});
