import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \Laravel\Fortify\Http\Controllers\AuthenticatedSessionController::store
* @see vendor/laravel/fortify/src/Http/Controllers/AuthenticatedSessionController.php:58
* @route '/login'
*/
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/login',
} satisfies RouteDefinition<["post"]>

/**
* @see \Laravel\Fortify\Http\Controllers\AuthenticatedSessionController::store
* @see vendor/laravel/fortify/src/Http/Controllers/AuthenticatedSessionController.php:58
* @route '/login'
*/
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \Laravel\Fortify\Http\Controllers\AuthenticatedSessionController::store
* @see vendor/laravel/fortify/src/Http/Controllers/AuthenticatedSessionController.php:58
* @route '/login'
*/
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

/**
* @see \Laravel\Fortify\Http\Controllers\AuthenticatedSessionController::store
* @see vendor/laravel/fortify/src/Http/Controllers/AuthenticatedSessionController.php:58
* @route '/login'
*/
const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(options),
    method: 'post',
})

/**
* @see \Laravel\Fortify\Http\Controllers\AuthenticatedSessionController::store
* @see vendor/laravel/fortify/src/Http/Controllers/AuthenticatedSessionController.php:58
* @route '/login'
*/
storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(options),
    method: 'post',
})

store.form = storeForm

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
export const link = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: link.url(args, options),
    method: 'get',
})

link.definition = {
    methods: ["get","head"],
    url: '/login/link/{user}/{nonce}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
link.url = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            user: args[0],
            nonce: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        user: args.user,
        nonce: args.nonce,
    }

    return link.definition.url
            .replace('{user}', parsedArgs.user.toString())
            .replace('{nonce}', parsedArgs.nonce.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
link.get = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: link.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
link.head = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: link.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
const linkForm = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: link.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
linkForm.get = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: link.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
linkForm.head = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: link.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

link.form = linkForm

const login = {
    store: Object.assign(store, store),
    link: Object.assign(link, link),
}

export default login