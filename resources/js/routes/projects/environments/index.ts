import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
export const update = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/projects/{project}/environments/{environment}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
update.url = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions) => {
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

    return update.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{environment}', parsedArgs.environment.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
update.patch = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

/**
* @see \App\Http\Controllers\Projects\ProjectSettingsController::update
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
const updateForm = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
* @see app/Http/Controllers/Projects/ProjectSettingsController.php:95
* @route '/projects/{project}/environments/{environment}'
*/
updateForm.patch = (args: { project: number | { id: number }, environment: number | { id: number } } | [project: number | { id: number }, environment: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

update.form = updateForm

const environments = {
    update: Object.assign(update, update),
}

export default environments