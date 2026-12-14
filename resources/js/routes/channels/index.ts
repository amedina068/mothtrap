import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition, applyUrlDefaults } from './../../wayfinder'
/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::index
* @see app/Http/Controllers/Organization/NotificationChannelController.php:31
* @route '/channels'
*/
export const index = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

index.definition = {
    methods: ["get","head"],
    url: '/channels',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::index
* @see app/Http/Controllers/Organization/NotificationChannelController.php:31
* @route '/channels'
*/
index.url = (options?: RouteQueryOptions) => {
    return index.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::index
* @see app/Http/Controllers/Organization/NotificationChannelController.php:31
* @route '/channels'
*/
index.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: index.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::index
* @see app/Http/Controllers/Organization/NotificationChannelController.php:31
* @route '/channels'
*/
index.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: index.url(options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::index
* @see app/Http/Controllers/Organization/NotificationChannelController.php:31
* @route '/channels'
*/
const indexForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::index
* @see app/Http/Controllers/Organization/NotificationChannelController.php:31
* @route '/channels'
*/
indexForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::index
* @see app/Http/Controllers/Organization/NotificationChannelController.php:31
* @route '/channels'
*/
indexForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: index.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

index.form = indexForm

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::store
* @see app/Http/Controllers/Organization/NotificationChannelController.php:55
* @route '/channels'
*/
export const store = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

store.definition = {
    methods: ["post"],
    url: '/channels',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::store
* @see app/Http/Controllers/Organization/NotificationChannelController.php:55
* @route '/channels'
*/
store.url = (options?: RouteQueryOptions) => {
    return store.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::store
* @see app/Http/Controllers/Organization/NotificationChannelController.php:55
* @route '/channels'
*/
store.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: store.url(options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::store
* @see app/Http/Controllers/Organization/NotificationChannelController.php:55
* @route '/channels'
*/
const storeForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::store
* @see app/Http/Controllers/Organization/NotificationChannelController.php:55
* @route '/channels'
*/
storeForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: store.url(options),
    method: 'post',
})

store.form = storeForm

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::update
* @see app/Http/Controllers/Organization/NotificationChannelController.php:74
* @route '/channels/{channel}'
*/
export const update = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

update.definition = {
    methods: ["patch"],
    url: '/channels/{channel}',
} satisfies RouteDefinition<["patch"]>

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::update
* @see app/Http/Controllers/Organization/NotificationChannelController.php:74
* @route '/channels/{channel}'
*/
update.url = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { channel: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { channel: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            channel: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        channel: typeof args.channel === 'object'
        ? args.channel.id
        : args.channel,
    }

    return update.definition.url
            .replace('{channel}', parsedArgs.channel.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::update
* @see app/Http/Controllers/Organization/NotificationChannelController.php:74
* @route '/channels/{channel}'
*/
update.patch = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: update.url(args, options),
    method: 'patch',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::update
* @see app/Http/Controllers/Organization/NotificationChannelController.php:74
* @route '/channels/{channel}'
*/
const updateForm = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: update.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::update
* @see app/Http/Controllers/Organization/NotificationChannelController.php:74
* @route '/channels/{channel}'
*/
updateForm.patch = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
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
* @see \App\Http\Controllers\Organization\NotificationChannelController::destroy
* @see app/Http/Controllers/Organization/NotificationChannelController.php:96
* @route '/channels/{channel}'
*/
export const destroy = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

destroy.definition = {
    methods: ["delete"],
    url: '/channels/{channel}',
} satisfies RouteDefinition<["delete"]>

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::destroy
* @see app/Http/Controllers/Organization/NotificationChannelController.php:96
* @route '/channels/{channel}'
*/
destroy.url = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { channel: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { channel: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            channel: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        channel: typeof args.channel === 'object'
        ? args.channel.id
        : args.channel,
    }

    return destroy.definition.url
            .replace('{channel}', parsedArgs.channel.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::destroy
* @see app/Http/Controllers/Organization/NotificationChannelController.php:96
* @route '/channels/{channel}'
*/
destroy.delete = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: destroy.url(args, options),
    method: 'delete',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::destroy
* @see app/Http/Controllers/Organization/NotificationChannelController.php:96
* @route '/channels/{channel}'
*/
const destroyForm = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: destroy.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'DELETE',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::destroy
* @see app/Http/Controllers/Organization/NotificationChannelController.php:96
* @route '/channels/{channel}'
*/
destroyForm.delete = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: destroy.url(args, {
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'DELETE',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

destroy.form = destroyForm

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::test
* @see app/Http/Controllers/Organization/NotificationChannelController.php:114
* @route '/channels/{channel}/test'
*/
export const test = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: test.url(args, options),
    method: 'post',
})

test.definition = {
    methods: ["post"],
    url: '/channels/{channel}/test',
} satisfies RouteDefinition<["post"]>

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::test
* @see app/Http/Controllers/Organization/NotificationChannelController.php:114
* @route '/channels/{channel}/test'
*/
test.url = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions) => {
    if (typeof args === 'string' || typeof args === 'number') {
        args = { channel: args }
    }

    if (typeof args === 'object' && !Array.isArray(args) && 'id' in args) {
        args = { channel: args.id }
    }

    if (Array.isArray(args)) {
        args = {
            channel: args[0],
        }
    }

    args = applyUrlDefaults(args)

    const parsedArgs = {
        channel: typeof args.channel === 'object'
        ? args.channel.id
        : args.channel,
    }

    return test.definition.url
            .replace('{channel}', parsedArgs.channel.toString())
            .replace(/\/+$/, '') + queryParams(options)
}

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::test
* @see app/Http/Controllers/Organization/NotificationChannelController.php:114
* @route '/channels/{channel}/test'
*/
test.post = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: test.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::test
* @see app/Http/Controllers/Organization/NotificationChannelController.php:114
* @route '/channels/{channel}/test'
*/
const testForm = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: test.url(args, options),
    method: 'post',
})

/**
* @see \App\Http\Controllers\Organization\NotificationChannelController::test
* @see app/Http/Controllers/Organization/NotificationChannelController.php:114
* @route '/channels/{channel}/test'
*/
testForm.post = (args: { channel: number | { id: number } } | [channel: number | { id: number } ] | number | { id: number }, options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: test.url(args, options),
    method: 'post',
})

test.form = testForm

const channels = {
    index: Object.assign(index, index),
    store: Object.assign(store, store),
    update: Object.assign(update, update),
    destroy: Object.assign(destroy, destroy),
    test: Object.assign(test, test),
}

export default channels