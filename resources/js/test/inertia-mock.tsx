import { act } from '@testing-library/react';
import type { ComponentProps, ReactNode } from 'react';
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
 * `router.visit` records each visit in `visits`, and `finishLastVisit`
 * ends the last one.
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

export function Form({
    action,
    method,
    className,
    children,
}: {
    action: string;
    method: string;
    className?: string;
    children: ReactNode | ((state: FormState) => ReactNode);
}) {
    return (
        <form action={action} method={method} className={className}>
            {typeof children === 'function' ? children(formState) : children}
        </form>
    );
}

type VisitOptions = {
    onSuccess?: (page: { props: Record<string, unknown> }) => void;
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

export const router = {
    visit(
        route: { url: string; method: string },
        options: VisitOptions = {},
    ): void {
        visits.push({ url: route.url, method: route.method, options });
    },
    reload: vi.fn(),
};

/**
 * Ends the last visit with success: it calls `onSuccess` with the page,
 * then `onFinish`.
 */
export function finishLastVisit(
    page: { props: Record<string, unknown> } = { props: {} },
): void {
    const visit = visits.at(-1);

    act(() => {
        visit?.options.onSuccess?.(page);
        visit?.options.onFinish?.();
    });
}
