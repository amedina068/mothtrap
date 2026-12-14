import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../../../../wayfinder'
/**
* @see \App\Http\Controllers\AgentDocsController::llms
* @see app/Http/Controllers/AgentDocsController.php:15
* @route '/llms.txt'
*/
export const llms = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: llms.url(options),
    method: 'get',
})

llms.definition = {
    methods: ["get","head"],
    url: '/llms.txt',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\AgentDocsController::llms
* @see app/Http/Controllers/AgentDocsController.php:15
* @route '/llms.txt'
*/
llms.url = (options?: RouteQueryOptions) => {
    return llms.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\AgentDocsController::llms
* @see app/Http/Controllers/AgentDocsController.php:15
* @route '/llms.txt'
*/
llms.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: llms.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\AgentDocsController::llms
* @see app/Http/Controllers/AgentDocsController.php:15
* @route '/llms.txt'
*/
llms.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: llms.url(options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\AgentDocsController::llms
* @see app/Http/Controllers/AgentDocsController.php:15
* @route '/llms.txt'
*/
const llmsForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: llms.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\AgentDocsController::llms
* @see app/Http/Controllers/AgentDocsController.php:15
* @route '/llms.txt'
*/
llmsForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: llms.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\AgentDocsController::llms
* @see app/Http/Controllers/AgentDocsController.php:15
* @route '/llms.txt'
*/
llmsForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: llms.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

llms.form = llmsForm

/**
* @see \App\Http\Controllers\AgentDocsController::skill
* @see app/Http/Controllers/AgentDocsController.php:22
* @route '/skill.md'
*/
export const skill = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: skill.url(options),
    method: 'get',
})

skill.definition = {
    methods: ["get","head"],
    url: '/skill.md',
} satisfies RouteDefinition<["get","head"]>

/**
* @see \App\Http\Controllers\AgentDocsController::skill
* @see app/Http/Controllers/AgentDocsController.php:22
* @route '/skill.md'
*/
skill.url = (options?: RouteQueryOptions) => {
    return skill.definition.url + queryParams(options)
}

/**
* @see \App\Http\Controllers\AgentDocsController::skill
* @see app/Http/Controllers/AgentDocsController.php:22
* @route '/skill.md'
*/
skill.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: skill.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\AgentDocsController::skill
* @see app/Http/Controllers/AgentDocsController.php:22
* @route '/skill.md'
*/
skill.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: skill.url(options),
    method: 'head',
})

/**
* @see \App\Http\Controllers\AgentDocsController::skill
* @see app/Http/Controllers/AgentDocsController.php:22
* @route '/skill.md'
*/
const skillForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: skill.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\AgentDocsController::skill
* @see app/Http/Controllers/AgentDocsController.php:22
* @route '/skill.md'
*/
skillForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: skill.url(options),
    method: 'get',
})

/**
* @see \App\Http\Controllers\AgentDocsController::skill
* @see app/Http/Controllers/AgentDocsController.php:22
* @route '/skill.md'
*/
skillForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: skill.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

skill.form = skillForm

const AgentDocsController = { llms, skill }

export default AgentDocsController