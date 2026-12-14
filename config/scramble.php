<?php

use App\Support\OpenApi\DocumentsErrorResponses;
use Dedoc\Scramble\OpenApiVersion;

return [
    /*
     * Which routes to document. String or array form; use Scramble::routes() for custom selection.
     *
     * 'api_path' => [
     *     'include' => 'api',
     *     'exclude' => ['api/internal'],
     * ],
     *
     * Without *, patterns match path segments (api matches api and api/users, not apiary).
     * With *, Str::is is used (e.g. api/v*).
     *
     * One static include → default server is /{include} and paths are stripped (/users).
     * Multiple includes or wildcards → server defaults to / and paths stay full (/api/users).
     * Override with `servers`, or use Scramble::registerApi() for separate bases.
     */
    'api_path' => 'api/v1',

    /*
     * Your API domain. By default, app domain is used. This is also a part of the default API routes
     * matcher, so when implementing your own, make sure you use this config if needed.
     */
    'api_domain' => null,

    /*
     * The path where your OpenAPI specification will be exported.
     */
    'export_path' => 'api.json',

    /*
     * Cache configuration for the generated OpenAPI document.
     *
     * Use `scramble:cache` to warm the cache and `scramble:clear` to invalidate it.
     */
    'cache' => [
        'key' => 'scramble.openapi',
        'store' => 'file',
    ],

    /*
     * OpenAPI version of the resulting document.
     */
    'openapi_version' => OpenApiVersion::V3_1,

    'info' => [
        /*
         * API version.
         */
        'version' => '1.0.0',

        /*
         * Description rendered on the home page of the API documentation (`/docs/api`).
         */
        'description' => implode("\n\n", [
            'The rustybar API reads the projects, issues, events and releases of one rustybar instance, and changes the state of issues. Each instance has its own URL.',
            'Send a Sanctum API token as a bearer token: `Authorization: Bearer <token>`. Make the token with `php artisan rustybar:token:create`. A token can have a list of abilities: `projects:read`, `projects:write`, `issues:read`, `issues:write` and `releases:read`. A token with no list of abilities can call each route. A route that needs an ability that the token does not have answers 403.',
            'Each request sees only the projects of the organizations of the token user. A project or an issue of another organization answers 404.',
            'Each list uses cursor pagination. The response is `{data, meta}`. `meta` has `per_page`, `total`, `next_cursor`, `prev_cursor`, `from` and `to`. A key with no value is null. Send `per_page` (1 to 100, default 25) and the `cursor` from `meta.next_cursor` or `meta.prev_cursor`. A cursor is an opaque string. Send it with the same filters and sort as the first request. A changed cursor, or a cursor of another sort, gets 422.',
            'Errors use the HTTP status code and a JSON body with `message`. A 422 response also has `errors`, with the messages for each field. Each user can send 300 requests a minute (the `RUSTYBAR_API_RATE_LIMIT` setting). A request over the limit gets 429 with a `Retry-After` header.',
            'Times are UTC, in the format `2026-12-11T10:00:00Z`.',
        ]),
    ],

    'ui' => [
        'title' => null,
    ],

    /*
     * Load Scramble's development tools on documentation pages. The docs are
     * public, and the dev tools show diagnostics of the code. Thus only
     * SCRAMBLE_DEV_TOOLS=true turns them on. APP_DEBUG does not.
     */
    'dev_tools' => [
        'enabled' => env('SCRAMBLE_DEV_TOOLS', false),
    ],

    'renderer' => 'elements',

    'renderers' => [
        /*
         * Stoplight Elements config options: https://docs.stoplight.io/docs/elements/b074dc47b2826-elements-configuration-options
         */
        'elements' => [
            'view' => 'scramble::docs',
            'theme' => 'light',
            'hideTryIt' => false,
            'hideSchemas' => false,
            'logo' => '',
            'tryItCredentialsPolicy' => 'include',
            'layout' => 'responsive',
            'router' => 'hash',
        ],
        /*
         * Scalar API reference config options: https://scalar.com/products/api-references/configuration
         */
        'scalar' => [
            'view' => 'scramble::scalar',
            'cdn' => 'https://cdn.jsdelivr.net/npm/@scalar/api-reference',
            'theme' => 'laravel',
            'proxyUrl' => 'https://proxy.scalar.com',
            'darkMode' => false,
            'showDeveloperTools' => 'never',
            'agent' => ['disabled' => true],
            'credentials' => 'include',
        ],
        'fabric' => [
            'view' => 'scramble::fabric',
        ],
    ],

    /*
     * The list of servers of the API. By default, when `null`, server URL will be created from
     * `scramble.api_path` and `scramble.api_domain` config variables. When providing an array, you
     * will need to specify the local server URL manually (if needed).
     *
     * Example of non-default config (final URLs are generated using Laravel `url` helper):
     *
     * ```php
     * 'servers' => [
     *     'Live' => 'api',
     *     'Prod' => 'https://scramble.dedoc.co/api',
     * ],
     * ```
     */
    'servers' => [
        'This instance' => 'api/v1',
    ],

    /**
     * Determines how Scramble stores the descriptions of enum cases.
     * Available options:
     * - 'description' – Case descriptions are stored as the enum schema's description using table formatting.
     * - 'extension' – Case descriptions are stored in the `x-enumDescriptions` enum schema extension.
     *
     *    @see https://redocly.com/docs-legacy/api-reference-docs/specification-extensions/x-enum-descriptions
     * - false - Case descriptions are ignored.
     */
    'enum_cases_description_strategy' => 'description',

    /**
     * Determines how Scramble stores the names of enum cases.
     * Available options:
     * - 'names' – Case names are stored in the `x-enumNames` enum schema extension.
     * - 'varnames' - Case names are stored in the `x-enum-varnames` enum schema extension.
     * - false - Case names are not stored.
     */
    'enum_cases_names_strategy' => false,

    /**
     * Whether to generate descriptions for enum cases that have no PHPDoc comment from name.
     * Available options:
     * - 'title' - Case names are converted to Title Case, e.g. `PendingReview`, `pendingReview` and
     *   `pending_review` all become "Pending Review".
     * - 'sentence' - Case names are converted to sentence case, e.g. `PendingReview`, `pendingReview` and
     *   `pending_review` all become "Pending review".
     * - 'as_is' - Cases names are documented as description as is.
     * - false - Case names are not stored as description.
     *
     * Where the descriptions are stored is controlled by `enum_cases_description_strategy`.
     */
    'enum_cases_auto_description_strategy' => false,

    /**
     * When Scramble encounters deep objects in query parameters, it flattens the parameters so the generated
     * OpenAPI document correctly describes the API. Flattening deep query parameters is relevant until
     * OpenAPI 3.2 is released and query string structure can be described properly.
     *
     * For example, this nested validation rule describes the object with `bar` property:
     * `['foo.bar' => ['required', 'int']]`.
     *
     * When `flatten_deep_query_parameters` is `true`, Scramble will document the parameter like so:
     * `{"name":"foo[bar]", "schema":{"type":"int"}, "required":true}`.
     *
     * When `flatten_deep_query_parameters` is `false`, Scramble will document the parameter like so:
     *  `{"name":"foo", "schema": {"type":"object", "properties":{"bar":{"type": "int"}}, "required": ["bar"]}, "required":true}`.
     */
    'flatten_deep_query_parameters' => true,

    /*
     * The API reference is public. It describes the routes and holds no data, and
     * docs/api/openapi.yaml is in the public repository. llms.txt links it, so each
     * caller must be able to open it.
     */
    'middleware' => [
        'web',
    ],

    'extensions' => [
        DocumentsErrorResponses::class,
    ],

    /*
     * Automatically document API security (OpenAPI `security` / `securitySchemes`) based on route
     * middleware.
     *
     * Disabled by default. Uncomment the line below to enable `MiddlewareAuthSecurityStrategy`.
     * When at least one documented route uses middleware matching the configured patterns (by default
     * `auth` and `auth:*`), bearer auth is applied globally. Routes without matching middleware are
     * marked as public (`security: []`).
     *
     * Set to `null` explicitly to disable. If you already configure security manually via
     * `afterOpenApiGenerated` / `extendOpenApi`, keep this disabled to avoid duplicate schemes.
     *
     * Customize with a class-string or [class, options]:
     *
     * 'security_strategy' => [
     *     \Dedoc\Scramble\SecurityDocumentation\MiddlewareAuthSecurityStrategy::class,
     *     [
     *         'middleware' => ['auth', 'auth:*'],
     *         'scheme' => \Dedoc\Scramble\Support\Generator\SecurityScheme::http('bearer'),
     *     ],
     * ],
     */
    // 'security_strategy' => \Dedoc\Scramble\SecurityDocumentation\MiddlewareAuthSecurityStrategy::class,
    'security_strategy' => null,
];
