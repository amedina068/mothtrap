import { queryParams, type RouteQueryOptions, type RouteDefinition, type RouteFormDefinition } from './../wayfinder'
/**
* @route '/login'
*/
export const login = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: login.url(options),
    method: 'get',
})

login.definition = {
    methods: ["get","head"],
    url: '/login',
} satisfies RouteDefinition<["get","head"]>

/**
* @route '/login'
*/
login.url = (options?: RouteQueryOptions) => {
    return login.definition.url + queryParams(options)
}

/**
* @route '/login'
*/
login.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: login.url(options),
    method: 'get',
})

/**
* @route '/login'
*/
login.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: login.url(options),
    method: 'head',
})

/**
* @route '/login'
*/
const loginForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: login.url(options),
    method: 'get',
})

/**
* @route '/login'
*/
loginForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: login.url(options),
    method: 'get',
})

/**
* @route '/login'
*/
loginForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: login.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

login.form = loginForm

/**
* @route '/logout'
*/
export const logout = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: logout.url(options),
    method: 'post',
})

logout.definition = {
    methods: ["post"],
    url: '/logout',
} satisfies RouteDefinition<["post"]>

/**
* @route '/logout'
*/
logout.url = (options?: RouteQueryOptions) => {
    return logout.definition.url + queryParams(options)
}

/**
* @route '/logout'
*/
logout.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: logout.url(options),
    method: 'post',
})

/**
* @route '/logout'
*/
const logoutForm = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: logout.url(options),
    method: 'post',
})

/**
* @route '/logout'
*/
logoutForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: logout.url(options),
    method: 'post',
})

logout.form = logoutForm

/**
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
* @route '/llms.txt'
*/
llms.url = (options?: RouteQueryOptions) => {
    return llms.definition.url + queryParams(options)
}

/**
* @route '/llms.txt'
*/
llms.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: llms.url(options),
    method: 'get',
})

/**
* @route '/llms.txt'
*/
llms.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: llms.url(options),
    method: 'head',
})

/**
* @route '/llms.txt'
*/
const llmsForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: llms.url(options),
    method: 'get',
})

/**
* @route '/llms.txt'
*/
llmsForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: llms.url(options),
    method: 'get',
})

/**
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
* @route '/skill.md'
*/
skill.url = (options?: RouteQueryOptions) => {
    return skill.definition.url + queryParams(options)
}

/**
* @route '/skill.md'
*/
skill.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: skill.url(options),
    method: 'get',
})

/**
* @route '/skill.md'
*/
skill.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: skill.url(options),
    method: 'head',
})

/**
* @route '/skill.md'
*/
const skillForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: skill.url(options),
    method: 'get',
})

/**
* @route '/skill.md'
*/
skillForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: skill.url(options),
    method: 'get',
})

/**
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

/**
* @route '/'
*/
export const home = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: home.url(options),
    method: 'get',
})

home.definition = {
    methods: ["get","head"],
    url: '/',
} satisfies RouteDefinition<["get","head"]>

/**
* @route '/'
*/
home.url = (options?: RouteQueryOptions) => {
    return home.definition.url + queryParams(options)
}

/**
* @route '/'
*/
home.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: home.url(options),
    method: 'get',
})

/**
* @route '/'
*/
home.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: home.url(options),
    method: 'head',
})

/**
* @route '/'
*/
const homeForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: home.url(options),
    method: 'get',
})

/**
* @route '/'
*/
homeForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: home.url(options),
    method: 'get',
})

/**
* @route '/'
*/
homeForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: home.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

home.form = homeForm

/**
* @route '/dashboard'
*/
export const dashboard = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: dashboard.url(options),
    method: 'get',
})

dashboard.definition = {
    methods: ["get","head","post","put","patch","delete","options","query"],
    url: '/dashboard',
} satisfies RouteDefinition<["get","head","post","put","patch","delete","options","query"]>

/**
* @route '/dashboard'
*/
dashboard.url = (options?: RouteQueryOptions) => {
    return dashboard.definition.url + queryParams(options)
}

/**
* @route '/dashboard'
*/
dashboard.get = (options?: RouteQueryOptions): RouteDefinition<'get'> => ({
    url: dashboard.url(options),
    method: 'get',
})

/**
* @route '/dashboard'
*/
dashboard.head = (options?: RouteQueryOptions): RouteDefinition<'head'> => ({
    url: dashboard.url(options),
    method: 'head',
})

/**
* @route '/dashboard'
*/
dashboard.post = (options?: RouteQueryOptions): RouteDefinition<'post'> => ({
    url: dashboard.url(options),
    method: 'post',
})

/**
* @route '/dashboard'
*/
dashboard.put = (options?: RouteQueryOptions): RouteDefinition<'put'> => ({
    url: dashboard.url(options),
    method: 'put',
})

/**
* @route '/dashboard'
*/
dashboard.patch = (options?: RouteQueryOptions): RouteDefinition<'patch'> => ({
    url: dashboard.url(options),
    method: 'patch',
})

/**
* @route '/dashboard'
*/
dashboard.delete = (options?: RouteQueryOptions): RouteDefinition<'delete'> => ({
    url: dashboard.url(options),
    method: 'delete',
})

/**
* @route '/dashboard'
*/
dashboard.options = (options?: RouteQueryOptions): RouteDefinition<'options'> => ({
    url: dashboard.url(options),
    method: 'options',
})

/**
* @route '/dashboard'
*/
dashboard.query = (options?: RouteQueryOptions): RouteDefinition<'query'> => ({
    url: dashboard.url(options),
    method: 'query',
})

/**
* @route '/dashboard'
*/
const dashboardForm = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: dashboard.url(options),
    method: 'get',
})

/**
* @route '/dashboard'
*/
dashboardForm.get = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: dashboard.url(options),
    method: 'get',
})

/**
* @route '/dashboard'
*/
dashboardForm.head = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: dashboard.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'HEAD',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

/**
* @route '/dashboard'
*/
dashboardForm.post = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: dashboard.url(options),
    method: 'post',
})

/**
* @route '/dashboard'
*/
dashboardForm.put = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: dashboard.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PUT',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @route '/dashboard'
*/
dashboardForm.patch = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: dashboard.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'PATCH',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @route '/dashboard'
*/
dashboardForm.delete = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: dashboard.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'DELETE',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

/**
* @route '/dashboard'
*/
dashboardForm.options = (options?: RouteQueryOptions): RouteFormDefinition<'get'> => ({
    action: dashboard.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'OPTIONS',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'get',
})

/**
* @route '/dashboard'
*/
dashboardForm.query = (options?: RouteQueryOptions): RouteFormDefinition<'post'> => ({
    action: dashboard.url({
        [options?.mergeQuery ? 'mergeQuery' : 'query']: {
            _method: 'QUERY',
            ...(options?.query ?? options?.mergeQuery ?? {}),
        }
    }),
    method: 'post',
})

dashboard.form = dashboardForm
