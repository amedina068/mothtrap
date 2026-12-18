import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../../wayfinder'
/**
* @route '/projects/{project}/issues/{issue}/suspects'
*/
export const refresh = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: refresh.url(args, options),
    method: 'post',
})

refresh.definition = {
    methods: ["post"],
    url: '/projects/{project}/issues/{issue}/suspects',
} satisfies RouteDefinition<["post"]>

/**
* @route '/projects/{project}/issues/{issue}/suspects'
*/
refresh.url = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions) => {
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

    return refresh.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{issue}', parsedArgs.issue.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/projects/{project}/issues/{issue}/suspects'
*/
refresh.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: refresh.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/issues/{issue}/suspects'
*/
const refreshForm = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: refresh.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/issues/{issue}/suspects'
*/
refreshForm.post = (args: { project: number | { id: number }, issue: number | { id: number } } | [project: number | { id: number }, issue: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: refresh.url(args, options),
    method: 'post',
})

refresh.form = refreshForm

const suspects = {
    refresh: Object.assign(refresh, refresh),
}

export default suspects