import type { ComponentProps, ReactNode } from 'react';

/**
 * A stand-in for `@inertiajs/react` in a page test. New page tests use it:
 *
 *     vi.mock('@inertiajs/react', () => import('@/test/inertia-mock'));
 *
 * `Form` renders a plain form with the action and the method of the route.
 * Its children get the state of the last `setFormState` call. `Link`
 * renders an `a`. With `as="button"`, it renders a button that has the
 * method of the route in `data-method`. `Head` renders nothing.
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

/**
 * The page object. `url` is the path of the test window. User 1 is signed
 * in, so a page that reads `auth.user` renders.
 */
export function usePage() {
    return {
        url: window.location.pathname,
        props: {
            auth: {
                user: {
                    id: 1,
                    name: 'Ana Example',
                    email: 'ana@example.com',
                    two_factor_enabled: false,
                },
            },
        },
    };
}
