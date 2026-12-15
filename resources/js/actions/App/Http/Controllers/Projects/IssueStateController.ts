import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../../wayfinder'
/**
* @see \App\Http\Controllers\Projects\IssueStateController::bulk
* @see app/Http/Controllers/Projects/IssueStateController.php:59
* @route '/projects/{project}/issues/bulk'
*/
export const bulk = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: bulk.url(args, options),
    method: 'post',
})

bulk.definition = {
    methods: ["post"],
    url: '/projects/{project}/issues/bulk',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Projects\IssueStateController::bulk
* @see app/Http/Controllers/Projects/IssueStateController.php:59
* @route '/projects/{project}/issues/bulk'
*/
bulk.url = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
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

    return bulk.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\IssueStateController::bulk
* @see app/Http/Controllers/Projects/IssueStateController.php:59
* @route '/projects/{project}/issues/bulk'
*/
bulk.post = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: bulk.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::bulk
* @see app/Http/Controllers/Projects/IssueStateController.php:59
* @route '/projects/{project}/issues/bulk'
*/
const bulkForm = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: bulk.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::bulk
* @see app/Http/Controllers/Projects/IssueStateController.php:59
* @route '/projects/{project}/issues/bulk'
*/
bulkForm.post = (args: { project: number | { id: number } } | [project: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: bulk.url(args, options),
    method: 'post',
})

bulk.form = bulkForm

/**
* @see \App\Http\Controllers\Projects\IssueStateController::status
* @see app/Http/Controllers/Projects/IssueStateController.php:34
* @route '/projects/{project}/issues/{issue}/status'
*/
export const status = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: status.url(args, options),
    method: 'post',
})

status.definition = {
    methods: ["post"],
    url: '/projects/{project}/issues/{issue}/status',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Projects\IssueStateController::status
* @see app/Http/Controllers/Projects/IssueStateController.php:34
* @route '/projects/{project}/issues/{issue}/status'
*/
status.url = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions) => {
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

    return status.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\IssueStateController::status
* @see app/Http/Controllers/Projects/IssueStateController.php:34
* @route '/projects/{project}/issues/{issue}/status'
*/
status.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: status.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::status
* @see app/Http/Controllers/Projects/IssueStateController.php:34
* @route '/projects/{project}/issues/{issue}/status'
*/
const statusForm = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: status.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::status
* @see app/Http/Controllers/Projects/IssueStateController.php:34
* @route '/projects/{project}/issues/{issue}/status'
*/
statusForm.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: status.url(args, options),
    method: 'post',
})

status.form = statusForm

/**
* @see \App\Http\Controllers\Projects\IssueStateController::assign
* @see app/Http/Controllers/Projects/IssueStateController.php:39
* @route '/projects/{project}/issues/{issue}/assignee'
*/
export const assign = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: assign.url(args, options),
    method: 'post',
})

assign.definition = {
    methods: ["post"],
    url: '/projects/{project}/issues/{issue}/assignee',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Projects\IssueStateController::assign
* @see app/Http/Controllers/Projects/IssueStateController.php:39
* @route '/projects/{project}/issues/{issue}/assignee'
*/
assign.url = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions) => {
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

    return assign.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\IssueStateController::assign
* @see app/Http/Controllers/Projects/IssueStateController.php:39
* @route '/projects/{project}/issues/{issue}/assignee'
*/
assign.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: assign.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::assign
* @see app/Http/Controllers/Projects/IssueStateController.php:39
* @route '/projects/{project}/issues/{issue}/assignee'
*/
const assignForm = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: assign.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::assign
* @see app/Http/Controllers/Projects/IssueStateController.php:39
* @route '/projects/{project}/issues/{issue}/assignee'
*/
assignForm.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: assign.url(args, options),
    method: 'post',
})

assign.form = assignForm

/**
* @see \App\Http\Controllers\Projects\IssueStateController::comment
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
export const comment = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: comment.url(args, options),
    method: 'post',
})

comment.definition = {
    methods: ["post"],
    url: '/projects/{project}/issues/{issue}/comments',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Projects\IssueStateController::comment
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
comment.url = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions) => {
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

    return comment.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\IssueStateController::comment
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
comment.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: comment.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::comment
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
const commentForm = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: comment.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::comment
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
commentForm.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: comment.url(args, options),
    method: 'post',
})

comment.form = commentForm

const IssueStateController = { bulk, status, assign, comment }

export default IssueStateController