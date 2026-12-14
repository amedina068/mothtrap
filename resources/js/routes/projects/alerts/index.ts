import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Http\Controllers\Projects\AlertRuleController::index
* @see app/Http/Controllers/Projects/AlertRuleController.php:29
* @route '/projects/{project}/alerts'
*/
export const index = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/projects/{project}/alerts',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::index
* @see app/Http/Controllers/Projects/AlertRuleController.php:29
* @route '/projects/{project}/alerts'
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
* @see \App\Http\Controllers\Projects\AlertRuleController::index
* @see app/Http/Controllers/Projects/AlertRuleController.php:29
* @route '/projects/{project}/alerts'
*/
index.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::index
* @see app/Http/Controllers/Projects/AlertRuleController.php:29
* @route '/projects/{project}/alerts'
*/
index.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::index
* @see app/Http/Controllers/Projects/AlertRuleController.php:29
* @route '/projects/{project}/alerts'
*/
const indexForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::index
* @see app/Http/Controllers/Projects/AlertRuleController.php:29
* @route '/projects/{project}/alerts'
*/
indexForm.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::index
* @see app/Http/Controllers/Projects/AlertRuleController.php:29
* @route '/projects/{project}/alerts'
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
* @see \App\Http\Controllers\Projects\AlertRuleController::store
* @see app/Http/Controllers/Projects/AlertRuleController.php:62
* @route '/projects/{project}/alerts'
*/
export const store = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/projects/{project}/alerts',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::store
* @see app/Http/Controllers/Projects/AlertRuleController.php:62
* @route '/projects/{project}/alerts'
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
* @see \App\Http\Controllers\Projects\AlertRuleController::store
* @see app/Http/Controllers/Projects/AlertRuleController.php:62
* @route '/projects/{project}/alerts'
*/
store.post = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::store
* @see app/Http/Controllers/Projects/AlertRuleController.php:62
* @route '/projects/{project}/alerts'
*/
const storeForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::store
* @see app/Http/Controllers/Projects/AlertRuleController.php:62
* @route '/projects/{project}/alerts'
*/
storeForm.post = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

store.form = storeForm

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::update
* @see app/Http/Controllers/Projects/AlertRuleController.php:77
* @route '/projects/{project}/alerts/{alertRule}'
*/
export const update = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/projects/{project}/alerts/{alertRule}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::update
* @see app/Http/Controllers/Projects/AlertRuleController.php:77
* @route '/projects/{project}/alerts/{alertRule}'
*/
update.url = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            alertRule: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        alertRule: typeof args.alertRule === 'object'
        ? args.alertRule.id
        : args.alertRule,
    }

    return update.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{alertRule}', parsedArgs.alertRule.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::update
* @see app/Http/Controllers/Projects/AlertRuleController.php:77
* @route '/projects/{project}/alerts/{alertRule}'
*/
update.patch = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::update
* @see app/Http/Controllers/Projects/AlertRuleController.php:77
* @route '/projects/{project}/alerts/{alertRule}'
*/
const updateForm = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::update
* @see app/Http/Controllers/Projects/AlertRuleController.php:77
* @route '/projects/{project}/alerts/{alertRule}'
*/
updateForm.patch = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
* @see \App\Http\Controllers\Projects\AlertRuleController::destroy
* @see app/Http/Controllers/Projects/AlertRuleController.php:99
* @route '/projects/{project}/alerts/{alertRule}'
*/
export const destroy = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/projects/{project}/alerts/{alertRule}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::destroy
* @see app/Http/Controllers/Projects/AlertRuleController.php:99
* @route '/projects/{project}/alerts/{alertRule}'
*/
destroy.url = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            alertRule: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        alertRule: typeof args.alertRule === 'object'
        ? args.alertRule.id
        : args.alertRule,
    }

    return destroy.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{alertRule}', parsedArgs.alertRule.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::destroy
* @see app/Http/Controllers/Projects/AlertRuleController.php:99
* @route '/projects/{project}/alerts/{alertRule}'
*/
destroy.delete = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::destroy
* @see app/Http/Controllers/Projects/AlertRuleController.php:99
* @route '/projects/{project}/alerts/{alertRule}'
*/
const destroyForm = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: destroy.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'DELETE',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\AlertRuleController::destroy
* @see app/Http/Controllers/Projects/AlertRuleController.php:99
* @route '/projects/{project}/alerts/{alertRule}'
*/
destroyForm.delete = (args: { project: number | { id: number }, alertRule: number | { id: number } } | [project: number | { id: number }, alertRule: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: destroy.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'DELETE',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

destroy.form = destroyForm

const alerts = {
    index: Object.assign(index, index),
    store: Object.assign(store, store),
    update: Object.assign(update, update),
    destroy: Object.assign(destroy, destroy),
}

export default alerts