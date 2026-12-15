import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @route '/projects/{project}/keys'
*/
export const index = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/projects/{project}/keys',
} satisfies RouteDefinition<["get","head"]>

/**
* @route '/projects/{project}/keys'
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
* @route '/projects/{project}/keys'
*/
index.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

/**
* @route '/projects/{project}/keys'
*/
index.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

/**
* @route '/projects/{project}/keys'
*/
const indexForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @route '/projects/{project}/keys'
*/
indexForm.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @route '/projects/{project}/keys'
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
* @route '/projects/{project}/keys'
*/
export const store = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/projects/{project}/keys',
} satisfies RouteDefinition<["post"]>

/**
* @route '/projects/{project}/keys'
*/
store.url = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return store.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/projects/{project}/keys'
*/
store.post = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/keys'
*/
const storeForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/keys'
*/
storeForm.post = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

store.form = storeForm

/**
* @route '/projects/{project}/keys/{key}'
*/
export const update = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/projects/{project}/keys/{key}',
} satisfies RouteDefinition<["patch"]>

/**
* @route '/projects/{project}/keys/{key}'
*/
update.url = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            key: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        key: typeof args.key === 'object'
        ? args.key.id
        : args.key,
    }

    return update.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/projects/{project}/keys/{key}'
*/
update.patch = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

/**
* @route '/projects/{project}/keys/{key}'
*/
const updateForm = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @route '/projects/{project}/keys/{key}'
*/
updateForm.patch = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

update.form = updateForm

/**
* @route '/projects/{project}/keys/{key}/rotate'
*/
export const rotate = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: rotate.url(args, options),
    method: 'post',
})

rotate.definition = {
    methods: ["post"],
    url: '/projects/{project}/keys/{key}/rotate',
} satisfies RouteDefinition<["post"]>

/**
* @route '/projects/{project}/keys/{key}/rotate'
*/
rotate.url = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            key: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        key: typeof args.key === 'object'
        ? args.key.id
        : args.key,
    }

    return rotate.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/projects/{project}/keys/{key}/rotate'
*/
rotate.post = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: rotate.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/keys/{key}/rotate'
*/
const rotateForm = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: rotate.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/keys/{key}/rotate'
*/
rotateForm.post = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: rotate.url(args, options),
    method: 'post',
})

rotate.form = rotateForm

/**
* @route '/projects/{project}/keys/{key}/reveal'
*/
export const reveal = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: reveal.url(args, options),
    method: 'post',
})

reveal.definition = {
    methods: ["post"],
    url: '/projects/{project}/keys/{key}/reveal',
} satisfies RouteDefinition<["post"]>

/**
* @route '/projects/{project}/keys/{key}/reveal'
*/
reveal.url = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            key: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        key: typeof args.key === 'object'
        ? args.key.id
        : args.key,
    }

    return reveal.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{key}', parsedArgs.key.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/projects/{project}/keys/{key}/reveal'
*/
reveal.post = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: reveal.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/keys/{key}/reveal'
*/
const revealForm = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: reveal.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/keys/{key}/reveal'
*/
revealForm.post = (args: { project: number | { id: number }, key: number | { id: number } } | [project: number | { id: number }, key: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: reveal.url(args, options),
    method: 'post',
})

reveal.form = revealForm

const keys = {
    index: Object.assign(index, index),
    store: Object.assign(store, store),
    update: Object.assign(update, update),
    rotate: Object.assign(rotate, rotate),
    reveal: Object.assign(reveal, reveal),
}

export default keys