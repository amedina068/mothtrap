import { act } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
import { useEffect, useRef, useState } from 'react';
import { vi } from 'vitest';

/**
 * A stand-in for `@inertiajs/react` in a page test. New page tests use it:
 *
 *     vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));
 *
 * `Form` renders a plain form with the action and the method of the route.
 * Its children get the state of the last `setFormState` call. `Link`
 * renders an `a`. With `as="button"`, it renders a button that has the
 * method of the route in `data-method`. `Head` renders nothing.
 * `usePage` returns the props of `setPageProps`. `router.visit` is a spy
 * that also records each visit in `visits`, and `finishLastVisit` ends the
 * last one. `useForm` keeps its data in state and records each submit.
 * Call `resetInertiaMock` in `beforeEach`.
 */
export type FormState = {
    errors: Record<string, string>;
    processing: boolean;
};

let formState: FormState = { errors: {}, processing: false };

/** Sets the state that `Form` gives to its children. Call it before render. */
export function setFormState(state: Partial<FormState> = {}): void {
    formState = { errors: {}, processing: false, ...state };
}

export function Head(): null {
    return null;
}

type Route = string | { url: string; method?: string };

export function Link({
    href,
    as,
    method,
    children,
    ...rest
}: Omit<ComponentProps<'a'>, 'href'> & {
    href: Route;
    as?: string;
    method?: string;
}) {
    const url = typeof href === 'string' ? href : href.url;

    if (as === 'button') {
        const verb = method ?? (typeof href === 'string' ? 'get' : href.method);

        return (
            <button type="button" data-href={url} data-method={verb}>
                {children}
            </button>
        );
    }

    return (
        <a href={url} {...rest}>
            {children}
        </a>
    );
}

type FormProps = {
    action: string;
    method: string;
    className?: string;
    onSuccess?: (page: MockPage) => void;
    children: ReactNode | ((state: FormState) => ReactNode);
};

const rendered: { form: FormProps | null } = { form: null };

/**
 * Ends a submit of the last rendered `Form` with success: it calls its
 * `onSuccess` with the page, for example a page with a flash.
 */
export function succeedLastForm(page: MockPage = { props: {} }): void {
    act(() => rendered.form?.onSuccess?.(page));
}

export function Form(props: FormProps) {
    const { action, method, className, children } = props;

    useEffect(() => {
        rendered.form = props;
    });

    return (
        <form action={action} method={method} className={className}>
            {typeof children === 'function' ? children(formState) : children}
        </form>
    );
}

let pageProps: Record<string, unknown> = {};

/**
 * Sets the props that `usePage` returns, over the default `auth`. Call it
 * before render.
 */
export function setPageProps(props: Record<string, unknown> = {}): void {
    pageProps = props;
}

let pageFlash: Record<string, unknown> = {};

/** Sets the flash that `usePage` returns. Call it before render. */
export function setPageFlash(flash: Record<string, unknown> = {}): void {
    pageFlash = flash;
}

let rescuedProps: string[] = [];

/** Sets the deferred props that the server could not load. */
export function setRescuedProps(names: string[] = []): void {
    rescuedProps = names;
}

/**
 * The page object. `url` is the path of the test window. User 1 is signed
 * in, so a page that reads `auth.user` renders. The props of
 * `setPageProps` come after `auth`.
 */
export function usePage() {
    return {
        url: window.location.pathname + window.location.search,
        flash: pageFlash,
        rescuedProps,
        props: {
            auth: {
                user: {
                    id: 1,
                    name: 'Ana Example',
                    email: 'ana@example.com',
                    two_factor_enabled: false,
                },
            },
            ...pageProps,
        },
    };
}

const remembered = new Map<string, unknown>();

/** Forgets the values of `useRemember`, as a new history entry does. */
export function forgetRemembered(): void {
    remembered.clear();
}

/** Keeps the value for the next mount, as the history entry does. */
export function useRemember<T>(initial: T, key = 'default') {
    const [state, setState] = useState<T>(() =>
        remembered.has(key) ? (remembered.get(key) as T) : initial,
    );

    useEffect(() => {
        remembered.set(key, state);
    }, [state, key]);

    return [state, setState] as const;
}

/** The page that a finished visit gives to `onSuccess`. */
export type MockPage = {
    props: Record<string, unknown>;
    flash?: Record<string, unknown>;
};

export type VisitOptions = {
    preserveState?: boolean;
    onSuccess?: (page: MockPage) => void;
    onFinish?: () => void;
    [option: string]: unknown;
};

export type RecordedVisit = {
    url: string;
    method: string;
    options: VisitOptions;
};

/** The visits of `router.visit` since the last `resetVisits` call. */
export const visits: RecordedVisit[] = [];

/** Clears `visits`. Call it in `beforeEach`. */
export function resetVisits(): void {
    visits.length = 0;
}

/**
 * A test reads the calls of `visit` and runs their callbacks, or reads
 * `visits`.
 */
export const router = {
    visit: vi.fn<
        (route: { url: string; method?: string }, options: VisitOptions) => void
    >((route, options = {}) => {
        visits.push({ url: route.url, method: route.method ?? 'get', options });
    }),
    reload: vi.fn(),
    remember: (value: unknown, key = 'default'): void => {
        remembered.set(key, value);
    },
    on: (type: 'navigate', listener: NavigateListener): (() => void) => {
        listeners[type].add(listener);

        return () => void listeners[type].delete(listener);
    },
};

type NavigateType = 'initial' | 'visit' | 'history';
type NavigateListener = (event: { detail: { type: NavigateType } }) => void;

const listeners = { navigate: new Set<NavigateListener>() };

/** Tells the `navigate` listeners that a page is on the screen. */
export function navigate(type: NavigateType): void {
    act(() =>
        listeners.navigate.forEach((listener) =>
            listener({ detail: { type } }),
        ),
    );
}

/**
 * Ends the last visit with success: it calls `onSuccess` with the page,
 * then `onFinish`.
 */
export function finishLastVisit(page: MockPage = { props: {} }): void {
    const visit = visits.at(-1);

    act(() => {
        visit?.options.onSuccess?.(page);
        visit?.options.onFinish?.();
    });
}

/** The data of each `useForm` submit, after its `transform`. */
export const submitted: Record<string, unknown>[] = [];

let nextFlash: Record<string, unknown> = {};

/** Sets the flash that the next `useForm` submit gives to `onFlash`. */
export function setFlash(flash: Record<string, unknown>): void {
    nextFlash = flash;
}

let nextFormPage: MockPage = { props: {} };

/** Sets the page that the next `useForm` submit gives to `onSuccess`. */
export function setFormPage(page: MockPage = { props: {} }): void {
    nextFormPage = page;
}

/**
 * A `useForm` with the errors and the processing of `setFormState`.
 * `setData` takes a field and its value, the new data, or a function that
 * gives the new data. `submit` records the data, then calls `onFlash` and
 * `onSuccess`. `reset` puts the start data back.
 */
export function useForm<T extends Record<string, unknown>>(initial: T) {
    const [data, setState] = useState(initial);
    const transform = useRef((value: T): object => value);

    return {
        data,
        ...formState,
        isDirty: JSON.stringify(data) !== JSON.stringify(initial),
        setDefaults: () => undefined,
        setData: (change: keyof T | T | ((data: T) => T), value?: unknown) =>
            setState((current) => {
                if (typeof change === 'function') {
                    return change(current);
                }

                return typeof change === 'object'
                    ? change
                    : { ...current, [change]: value };
            }),
        reset: () => setState(initial),
        transform: (callback: (value: T) => object) => {
            transform.current = callback;
        },
        submit: (
            _route: unknown,
            options: {
                onFlash?: (flash: Record<string, unknown>) => void;
                onSuccess?: (page: MockPage) => void;
            } = {},
        ) => {
            submitted.push(transform.current(data) as Record<string, unknown>);
            options.onFlash?.(nextFlash);
            options.onSuccess?.(nextFormPage);
        },
    };
}

/** Puts every value of this mock back to its start value. */
export function resetInertiaMock(): void {
    setFormState();
    setPageProps();
    setPageFlash();
    setRescuedProps();
    setFlash({});
    setFormPage();
    forgetRemembered();
    submitted.length = 0;
    resetVisits();
    listeners.navigate.clear();
    router.visit.mockReset();
    router.reload.mockReset();
}
