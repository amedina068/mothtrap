import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../wayfinder'
/**
* @see \App\Http\Controllers\Projects\IssueStateController::store
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
export const store = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/projects/{project}/issues/{issue}/comments',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Projects\IssueStateController::store
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
store.url = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions) => {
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

    return store.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Projects\IssueStateController::store
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
store.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::store
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
const storeForm = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Projects\IssueStateController::store
* @see app/Http/Controllers/Projects/IssueStateController.php:44
* @route '/projects/{project}/issues/{issue}/comments'
*/
storeForm.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(args, options),
    method: 'post',
})

store.form = storeForm

const comments = {
    store: Object.assign(store, store),
}

export default comments