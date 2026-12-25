import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../../wayfinder'
/**
* @route '/projects/{project}/channels/{channel}'
*/
export const join = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: join.url(args, options),
    method: 'post',
})

join.definition = {
    methods: ["post"],
    url: '/projects/{project}/channels/{channel}',
} satisfies RouteDefinition<["post"]>

/**
* @route '/projects/{project}/channels/{channel}'
*/
join.url = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            channel: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        channel: typeof args.channel === 'object'
        ? args.channel.id
        : args.channel,
    }

    return join.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{channel}', parsedArgs.channel.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/projects/{project}/channels/{channel}'
*/
join.post = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: join.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/channels/{channel}'
*/
const joinForm = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: join.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/channels/{channel}'
*/
joinForm.post = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: join.url(args, options),
    method: 'post',
})

join.form = joinForm

/**
* @route '/projects/{project}/channels/{channel}/test'
*/
export const test = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: test.url(args, options),
    method: 'post',
})

test.definition = {
    methods: ["post"],
    url: '/projects/{project}/channels/{channel}/test',
} satisfies RouteDefinition<["post"]>

/**
* @route '/projects/{project}/channels/{channel}/test'
*/
test.url = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions) => {
    if (Array.isArray(args)) {
        args = {
            project: args[0],
            channel: args[1],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        project: typeof args.project === 'object'
        ? args.project.id
        : args.project,
        channel: typeof args.channel === 'object'
        ? args.channel.id
        : args.channel,
    }

    return test.definition.url
            .replace('{project}', parsedArgs.project.toString())
            .replace('{channel}', parsedArgs.channel.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @route '/projects/{project}/channels/{channel}/test'
*/
test.post = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: test.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/channels/{channel}/test'
*/
const testForm = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: test.url(args, options),
    method: 'post',
})

/**
* @route '/projects/{project}/channels/{channel}/test'
*/
testForm.post = (args: { project: number | { id: number }, channel: number | { id: number } } | [project: number | { id: number }, channel: number | { id: number } ], options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: test.url(args, options),
    method: 'post',
})

test.form = testForm

const channels = {
    join: Object.assign(join, join),
    test: Object.assign(test, test),
}

export default channels
