import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @route '/api/v1/issues/{issue}/comments'
*/
export const index = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/api/v1/issues/{issue}/comments',
} satisfies RouteDefinition<["get","head"]>

/**
* @route '/api/v1/issues/{issue}/comments'
*/
index.url = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { issue: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { issue: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            issue: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        issue: typeof args.issue === 'object'
        ? args.issue.id
        : args.issue,
    }

    return index.definition.url
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/api/v1/issues/{issue}/comments'
*/
index.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/issues/{issue}/comments'
*/
index.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

/**
* @route '/api/v1/issues/{issue}/comments'
*/
const indexForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/issues/{issue}/comments'
*/
indexForm.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/issues/{issue}/comments'
*/
indexForm.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

index.form = indexForm

/**
* @route '/api/v1/issues/{issue}/comments'
*/
export const store = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/api/v1/issues/{issue}/comments',
} satisfies RouteDefinition<["post"]>

/**
* @route '/api/v1/issues/{issue}/comments'
*/
store.url = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { issue: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { issue: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            issue: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        issue: typeof args.issue === 'object'
        ? args.issue.id
        : args.issue,
    }

    return store.definition.url
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/api/v1/issues/{issue}/comments'
*/
store.post = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

/**
* @route '/api/v1/issues/{issue}/comments'
*/
const storeForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

/**
* @route '/api/v1/issues/{issue}/comments'
*/
storeForm.post = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

store.form = storeForm

const comments = {
    index: Object.assign(index, index),
    store: Object.assign(store, store),
}

export default comments