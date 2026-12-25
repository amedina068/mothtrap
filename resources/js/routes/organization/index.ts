import { queryParams, type RouteQueryOptions, type RouteDefinition } from './../../wayfinder'

/**
* @route '/organization'
*/
export const update = (options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/organization',
} satisfies RouteDefinition<["patch"]>

/**
* @route '/organization'
*/
update.url = (options?: RouteQueryOptions) => {
    return update.definition.url + queryParams(options)
}

const organization = {
    update: Object.assign(update, update),
}

export default organization
