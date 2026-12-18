import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @route '/api/v1/projects/{project}/releases'
*/
export const index = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/api/v1/projects/{project}/releases',
} satisfies RouteDefinition<["get","head"]>

/**
* @route '/api/v1/projects/{project}/releases'
*/
index.url = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { project: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { project: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            project: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
    }

    return index.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/api/v1/projects/{project}/releases'
*/
index.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/projects/{project}/releases'
*/
index.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

/**
* @route '/api/v1/projects/{project}/releases'
*/
const indexForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/projects/{project}/releases'
*/
indexForm.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/projects/{project}/releases'
*/
indexForm.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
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
* @route '/api/v1/projects/{project}/releases/{release}/deploys'
*/
export const deploys = (args: { project: number | { id: number }, release: number | { id: number } } | [project: number | { id: number }, release: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: deploys.url(args, options),
    method: 'get',
})

deploys.definition = {
    methods: ["get","head"],
    url: '/api/v1/projects/{project}/releases/{release}/deploys',
} satisfies RouteDefinition<["get","head"]>

/**
* @route '/api/v1/projects/{project}/releases/{release}/deploys'
*/
deploys.url = (args: { project: number | { id: number }, release: number | { id: number } } | [project: number | { id: number }, release: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            release: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        release: typeof args.release === 'object'
        ? args.release.id
        : args.release,
    }

    return deploys.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{release}', parsedArgs.release.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/api/v1/projects/{project}/releases/{release}/deploys'
*/
deploys.get = (args: { project: number | { id: number }, release: number | { id: number } } | [project: number | { id: number }, release: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: deploys.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/projects/{project}/releases/{release}/deploys'
*/
deploys.head = (args: { project: number | { id: number }, release: number | { id: number } } | [project: number | { id: number }, release: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: deploys.url(args, options),
    method: 'head',
})

/**
* @route '/api/v1/projects/{project}/releases/{release}/deploys'
*/
const deploysForm = (args: { project: number | { id: number }, release: number | { id: number } } | [project: number | { id: number }, release: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: deploys.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/projects/{project}/releases/{release}/deploys'
*/
deploysForm.get = (args: { project: number | { id: number }, release: number | { id: number } } | [project: number | { id: number }, release: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: deploys.url(args, options),
    method: 'get',
})

/**
* @route '/api/v1/projects/{project}/releases/{release}/deploys'
*/
deploysForm.head = (args: { project: number | { id: number }, release: number | { id: number } } | [project: number | { id: number }, release: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: deploys.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

deploys.form = deploysForm

const releases = {
    index: Object.assign(index, index),
    deploys: Object.assign(deploys, deploys),
}

export default releases