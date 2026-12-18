import { queryParams, type RouteQueryOptions, type RouteDefinition, applyUrlDefaults } from './../../../../wayfinder'
/**
* @route '/integrations/github/installations/create'
*/
export const create = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: create.url(options),
    method: 'get',
})

create.definition = {
    methods: ["get","head"],
    url: '/integrations/github/installations/create',
} satisfies RouteDefinition<["get","head"]>

/**
* @route '/integrations/github/installations/create'
*/
create.url = (options?: RouteQueryOptions) => {
    return create.definition.url + queryParams(options)
}

/**
* @route '/integrations/github/installations/{installation}'
*/
export const destroy = (args: { installation: number | { id: number } } | [installation: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/integrations/github/installations/{installation}',
} satisfies RouteDefinition<["delete"]>

/**
* @route '/integrations/github/installations/{installation}'
*/
destroy.url = (args: { installation: number | { id: number } } | [installation: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { installation: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { installation: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            installation: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        installation: typeof args.installation === 'object'
        ? args.installation.id
        : args.installation,
    }

    return destroy.definition.url
            .replace('{installation}', parsedArgs.installation.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

const installations = {
    create: Object.assign(create, create),
    destroy: Object.assign(destroy, destroy),
}

export default installations
