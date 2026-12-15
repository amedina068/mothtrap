import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::edit
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:32
* @route '/projects/{project}/settings'
*/
export const edit = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: edit.url(args, options),
    method: 'get',
})

edit.definition = {
    methods: ["get","head"],
    url: '/projects/{project}/settings',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::edit
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:32
* @route '/projects/{project}/settings'
*/
edit.url = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return edit.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::edit
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:32
* @route '/projects/{project}/settings'
*/
edit.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: edit.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::edit
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:32
* @route '/projects/{project}/settings'
*/
edit.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: edit.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::edit
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:32
* @route '/projects/{project}/settings'
*/
const editForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: edit.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::edit
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:32
* @route '/projects/{project}/settings'
*/
editForm.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: edit.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::edit
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:32
* @route '/projects/{project}/settings'
*/
editForm.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: edit.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

edit.form = editForm

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:59
* @route '/projects/{project}/settings'
*/
export const update = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/projects/{project}/settings',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:59
* @route '/projects/{project}/settings'
*/
update.url = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return update.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:59
* @route '/projects/{project}/settings'
*/
update.patch = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:59
* @route '/projects/{project}/settings'
*/
const updateForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:59
* @route '/projects/{project}/settings'
*/
updateForm.patch = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
* @see \App\Http\Controllers\Projects\ProjectSettingsController::environment
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
export const environment = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: environment.url(args, options),
    method: 'patch',
})

environment.definition = {
    methods: ["patch"],
    url: '/projects/{project}/environments/{environment}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::environment
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
environment.url = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            environment: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        environment: typeof args.environment === 'object'
        ? args.environment.id
        : args.environment,
    }

    return environment.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{environment}', parsedArgs.environment.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::environment
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
environment.patch = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: environment.url(args, options),
    method: 'patch',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::environment
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
const environmentForm = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: environment.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::environment
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
environmentForm.patch = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: environment.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

environment.form = environmentForm

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::destroy
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:109
* @route '/projects/{project}'
*/
export const destroy = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/projects/{project}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::destroy
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:109
* @route '/projects/{project}'
*/
destroy.url = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return destroy.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::destroy
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:109
* @route '/projects/{project}'
*/
destroy.delete = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::destroy
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:109
* @route '/projects/{project}'
*/
const destroyForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: destroy.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'DELETE',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::destroy
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:109
* @route '/projects/{project}'
*/
destroyForm.delete = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: destroy.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'DELETE',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

destroy.form = destroyForm

const ProjectSettingsController = { edit, update, environment, destroy }

export default ProjectSettingsController