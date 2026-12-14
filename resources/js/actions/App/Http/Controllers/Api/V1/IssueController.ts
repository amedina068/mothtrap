import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:43
* @route '/api/v1/projects/{project}/issues'
*/
export const index = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/api/v1/projects/{project}/issues',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:43
* @route '/api/v1/projects/{project}/issues'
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
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:43
* @route '/api/v1/projects/{project}/issues'
*/
index.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:43
* @route '/api/v1/projects/{project}/issues'
*/
index.head = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:43
* @route '/api/v1/projects/{project}/issues'
*/
const indexForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:43
* @route '/api/v1/projects/{project}/issues'
*/
indexForm.get = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::index
* @see app/Http/Controllers/Api/V1/IssueController.php:43
* @route '/api/v1/projects/{project}/issues'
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

/**
* @see \App\Http\Controllers\Api\V1\IssueController::events
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
export const events = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: events.url(args, options),
    method: 'get',
})

events.definition = {
    methods: ["get","head"],
    url: '/api/v1/issues/{issue}/events',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Api\V1\IssueController::events
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
events.url = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return events.definition.url
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Api\V1\IssueController::events
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
events.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: events.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::events
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
events.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: events.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::events
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
const eventsForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: events.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::events
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
eventsForm.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: events.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::events
* @see app/Http/Controllers/Api/V1/IssueController.php:143
* @route '/api/v1/issues/{issue}/events'
*/
eventsForm.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: events.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

events.form = eventsForm

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comments
* @see app/Http/Controllers/Api/V1/IssueController.php:106
* @route '/api/v1/issues/{issue}/comments'
*/
export const comments = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: comments.url(args, options),
    method: 'get',
})

comments.definition = {
    methods: ["get","head"],
    url: '/api/v1/issues/{issue}/comments',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comments
* @see app/Http/Controllers/Api/V1/IssueController.php:106
* @route '/api/v1/issues/{issue}/comments'
*/
comments.url = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return comments.definition.url
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comments
* @see app/Http/Controllers/Api/V1/IssueController.php:106
* @route '/api/v1/issues/{issue}/comments'
*/
comments.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: comments.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comments
* @see app/Http/Controllers/Api/V1/IssueController.php:106
* @route '/api/v1/issues/{issue}/comments'
*/
comments.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: comments.url(args, options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comments
* @see app/Http/Controllers/Api/V1/IssueController.php:106
* @route '/api/v1/issues/{issue}/comments'
*/
const commentsForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: comments.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comments
* @see app/Http/Controllers/Api/V1/IssueController.php:106
* @route '/api/v1/issues/{issue}/comments'
*/
commentsForm.get = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: comments.url(args, options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comments
* @see app/Http/Controllers/Api/V1/IssueController.php:106
* @route '/api/v1/issues/{issue}/comments'
*/
commentsForm.head = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: comments.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

comments.form = commentsForm

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comment
* @see app/Http/Controllers/Api/V1/IssueController.php:124
* @route '/api/v1/issues/{issue}/comments'
*/
export const comment = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: comment.url(args, options),
    method: 'post',
})

comment.definition = {
    methods: ["post"],
    url: '/api/v1/issues/{issue}/comments',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comment
* @see app/Http/Controllers/Api/V1/IssueController.php:124
* @route '/api/v1/issues/{issue}/comments'
*/
comment.url = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return comment.definition.url
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comment
* @see app/Http/Controllers/Api/V1/IssueController.php:124
* @route '/api/v1/issues/{issue}/comments'
*/
comment.post = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: comment.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comment
* @see app/Http/Controllers/Api/V1/IssueController.php:124
* @route '/api/v1/issues/{issue}/comments'
*/
const commentForm = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: comment.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Api\V1\IssueController::comment
* @see app/Http/Controllers/Api/V1/IssueController.php:124
* @route '/api/v1/issues/{issue}/comments'
*/
commentForm.post = (args: { issue: number | { id: number } } | [issue: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: comment.url(args, options),
    method: 'post',
})

comment.form = commentForm

const IssueController = { index, show, update, events, comments, comment }

export default IssueController