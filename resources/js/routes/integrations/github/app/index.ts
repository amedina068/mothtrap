import { queryParams, type RouteQueryOptions, type RouteDefinition, applyUrlDefaults } from './../../../../wayfinder'
/**
* @route '/integrations/github/app'
*/
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/integrations/github/app',
} satisfies RouteDefinition<["post"]>

/**
* @route '/integrations/github/app'
*/
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @route '/integrations/github/app/{app}'
*/
export const destroy = (args: { app: number | { id: number } } | [app: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/integrations/github/app/{app}',
} satisfies RouteDefinition<["delete"]>

/**
* @route '/integrations/github/app/{app}'
*/
destroy.url = (args: { app: number | { id: number } } | [app: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { app: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { app: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            app: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        app: typeof args.app === 'object'
        ? args.app.id
        : args.app,
    }

    return destroy.definition.url
            .replace('{app}', parsedArgs.app.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

const app = {
    store: Object.assign(store, store),
    destroy: Object.assign(destroy, destroy),
}

export default app
