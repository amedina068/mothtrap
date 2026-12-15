import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Projects\IssueController::index
* @see app/Http/Controllers/Projects/IssueController.php:38
* @route '/projects/{project}/issues'
*/
export const index = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/projects/{project}/issues',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Projects\IssueController::index
* @see app/Http/Controllers/Projects/IssueController.php:38
* @route '/projects/{project}/issues'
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
* @see \App\Http\Controllers\Projects\IssueController::index
* @see app/Http/Controllers/Projects/IssueController.php:38
* @route '/projects/{project}/issues'
*/
index.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::index
* @see app/Http/Controllers/Projects/IssueController.php:38
* @route '/projects/{project}/issues'
*/
index.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::index
* @see app/Http/Controllers/Projects/IssueController.php:38
* @route '/projects/{project}/issues'
*/
const indexForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::index
* @see app/Http/Controllers/Projects/IssueController.php:38
* @route '/projects/{project}/issues'
*/
indexForm.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::index
* @see app/Http/Controllers/Projects/IssueController.php:38
* @route '/projects/{project}/issues'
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
* @see \App\Http\Controllers\Projects\IssueController::show
* @see app/Http/Controllers/Projects/IssueController.php:91
* @route '/projects/{project}/issues/{issue}'
*/
export const show = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

show.definition = {
    methods: ["get","head"],
    url: '/projects/{project}/issues/{issue}',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Projects\IssueController::show
* @see app/Http/Controllers/Projects/IssueController.php:91
* @route '/projects/{project}/issues/{issue}'
*/
show.url = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            issue: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        issue: typeof args.issue === 'object'
        ? args.issue.id
        : args.issue,
    }

    return show.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\IssueController::show
* @see app/Http/Controllers/Projects/IssueController.php:91
* @route '/projects/{project}/issues/{issue}'
*/
show.get = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::show
* @see app/Http/Controllers/Projects/IssueController.php:91
* @route '/projects/{project}/issues/{issue}'
*/
show.head = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: show.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::show
* @see app/Http/Controllers/Projects/IssueController.php:91
* @route '/projects/{project}/issues/{issue}'
*/
const showForm = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::show
* @see app/Http/Controllers/Projects/IssueController.php:91
* @route '/projects/{project}/issues/{issue}'
*/
showForm.get = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Projects\IssueController::show
* @see app/Http/Controllers/Projects/IssueController.php:91
* @route '/projects/{project}/issues/{issue}'
*/
showForm.head = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: show.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

show.form = showForm

const IssueController = { index, show }

export default IssueController