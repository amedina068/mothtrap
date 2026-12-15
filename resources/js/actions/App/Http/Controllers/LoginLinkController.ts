import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../wayfinder'
/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
const LoginLinkController = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: LoginLinkController.url(args, options),
    method: 'get',
})

LoginLinkController.definition = {
    methods: ["get","head"],
    url: '/login/link/{user}/{nonce}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
LoginLinkController.url = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions) => {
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

    return LoginLinkController.definition.url
            .replace('{user}', parsedArgs.user.toString())
            .replace('{nonce}', parsedArgs.nonce.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
LoginLinkController.get = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: LoginLinkController.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
LoginLinkController.head = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: LoginLinkController.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
const LoginLinkControllerForm = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: LoginLinkController.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
LoginLinkControllerForm.get = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: LoginLinkController.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\LoginLinkController::__invoke
* @see app/Http/Controllers/LoginLinkController.php:24
* @route '/login/link/{user}/{nonce}'
*/
LoginLinkControllerForm.head = (args: { user: string | number, nonce: string | number } | [user: string | number, nonce: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: LoginLinkController.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

LoginLinkController.form = LoginLinkControllerForm

export default LoginLinkController