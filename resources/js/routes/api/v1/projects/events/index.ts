import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Api\V1\EventController::show
* @see app/Http/Controllers/Api/V1/EventController.php:26
* @route '/api/v1/projects/{project}/events/{eventId}'
*/
export const show = (args: { project: number | { id: number }, eventId: string | number } | [project: number | { id: number }, eventId: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/api/v1/projects/{project}/events/{eventId}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Api\V1\EventController::show
* @see app/Http/Controllers/Api/V1/EventController.php:26
* @route '/api/v1/projects/{project}/events/{eventId}'
*/
show.url = (args: { project: number | { id: number }, eventId: string | number } | [project: number | { id: number }, eventId: string | number ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            eventId: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        eventId: args.eventId,
    }

    return show.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{eventId}', parsedArgs.eventId.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Api\V1\EventController::show
* @see app/Http/Controllers/Api/V1/EventController.php:26
* @route '/api/v1/projects/{project}/events/{eventId}'
*/
show.get = (args: { project: number | { id: number }, eventId: string | number } | [project: number | { id: number }, eventId: string | number ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\EventController::show
* @see app/Http/Controllers/Api/V1/EventController.php:26
* @route '/api/v1/projects/{project}/events/{eventId}'
*/
show.head = (args: { project: number | { id: number }, eventId: string | number } | [project: number | { id: number }, eventId: string | number ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Api\V1\EventController::show
* @see app/Http/Controllers/Api/V1/EventController.php:26
* @route '/api/v1/projects/{project}/events/{eventId}'
*/
const showForm = (args: { project: number | { id: number }, eventId: string | number } | [project: number | { id: number }, eventId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\EventController::show
* @see app/Http/Controllers/Api/V1/EventController.php:26
* @route '/api/v1/projects/{project}/events/{eventId}'
*/
showForm.get = (args: { project: number | { id: number }, eventId: string | number } | [project: number | { id: number }, eventId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\EventController::show
* @see app/Http/Controllers/Api/V1/EventController.php:26
* @route '/api/v1/projects/{project}/events/{eventId}'
*/
showForm.head = (args: { project: number | { id: number }, eventId: string | number } | [project: number | { id: number }, eventId: string | number ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

show.form = showForm

const events = {
    show: Object.assign(show, show),
}

export default events