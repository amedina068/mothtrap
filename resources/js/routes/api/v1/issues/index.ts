import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../wayfinder'
import events from './events'
import comments from './comments'
/**
* @see \App\Http\Controllers\Api\V1\IssueController::show
* @see app/Http/Controllers/Api/V1/IssueController.php:66
* @route '/api/v1/issues/{issue}'
*/
export const show = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/api/v1/issues/{issue}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Api\V1\IssueController::show
* @see app/Http/Controllers/Api/V1/IssueController.php:66
* @route '/api/v1/issues/{issue}'
*/
show.url = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return show.definition.url
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Api\V1\IssueController::show
* @see app/Http/Controllers/Api/V1/IssueController.php:66
* @route '/api/v1/issues/{issue}'
*/
show.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::show
* @see app/Http/Controllers/Api/V1/IssueController.php:66
* @route '/api/v1/issues/{issue}'
*/
show.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::show
* @see app/Http/Controllers/Api/V1/IssueController.php:66
* @route '/api/v1/issues/{issue}'
*/
const showForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::show
* @see app/Http/Controllers/Api/V1/IssueController.php:66
* @route '/api/v1/issues/{issue}'
*/
showForm.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::show
* @see app/Http/Controllers/Api/V1/IssueController.php:66
* @route '/api/v1/issues/{issue}'
*/
showForm.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

show.form = showForm

/**
* @see \App\Http\Controllers\Api\V1\IssueController::update
* @see app/Http/Controllers/Api/V1/IssueController.php:93
* @route '/api/v1/issues/{issue}'
*/
export const update = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/api/v1/issues/{issue}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Http\Controllers\Api\V1\IssueController::update
* @see app/Http/Controllers/Api/V1/IssueController.php:93
* @route '/api/v1/issues/{issue}'
*/
update.url = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return update.definition.url
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Api\V1\IssueController::update
* @see app/Http/Controllers/Api/V1/IssueController.php:93
* @route '/api/v1/issues/{issue}'
*/
update.patch = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::update
* @see app/Http/Controllers/Api/V1/IssueController.php:93
* @route '/api/v1/issues/{issue}'
*/
const updateForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::update
* @see app/Http/Controllers/Api/V1/IssueController.php:93
* @route '/api/v1/issues/{issue}'
*/
updateForm.patch = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

update.form = updateForm

const issues = {
    show: Object.assign(show, show),
    update: Object.assign(update, update),
    events: Object.assign(events, events),
    comments: Object.assign(comments, comments),
}

export default issues