import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Projects\FirstEventController::__invoke
* @see app/Http/Controllers/Projects/FirstEventController.php:37
* @route '/projects/{project}/first-event'
*/
const FirstEventController = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: FirstEventController.url(args, options),
    method: 'get',
})

FirstEventController.definition = {
    methods: ["get","head"],
    url: '/projects/{project}/first-event',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Projects\FirstEventController::__invoke
* @see app/Http/Controllers/Projects/FirstEventController.php:37
* @route '/projects/{project}/first-event'
*/
FirstEventController.url = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return FirstEventController.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\FirstEventController::__invoke
* @see app/Http/Controllers/Projects/FirstEventController.php:37
* @route '/projects/{project}/first-event'
*/
FirstEventController.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: FirstEventController.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\FirstEventController::__invoke
* @see app/Http/Controllers/Projects/FirstEventController.php:37
* @route '/projects/{project}/first-event'
*/
FirstEventController.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: FirstEventController.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Projects\FirstEventController::__invoke
* @see app/Http/Controllers/Projects/FirstEventController.php:37
* @route '/projects/{project}/first-event'
*/
const FirstEventControllerForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: FirstEventController.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\FirstEventController::__invoke
* @see app/Http/Controllers/Projects/FirstEventController.php:37
* @route '/projects/{project}/first-event'
*/
FirstEventControllerForm.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: FirstEventController.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\FirstEventController::__invoke
* @see app/Http/Controllers/Projects/FirstEventController.php:37
* @route '/projects/{project}/first-event'
*/
FirstEventControllerForm.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: FirstEventController.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

FirstEventController.form = FirstEventControllerForm

export default FirstEventController