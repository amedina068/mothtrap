import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
export const index = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/api/v1/issues/{issue}/events',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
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
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
index.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
index.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
const indexForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
indexForm.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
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

const events = {
    index: Object.assign(index, index),
}

export default events