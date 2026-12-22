#!/usr/bin/env node
/**
 * Builds the Postman collection and the Postman environment from the two
 * OpenAPI documents:
 *
 * - docs/api/openapi.json: the REST API under /api/v1.
 * - docs/api/ingest-v1.openapi.json: the ingest endpoint of the protocol v1.
 *
 * The YAML files are the source. A Rust test keeps each JSON copy the same
 * as its YAML file, so this script reads only JSON and needs no package.
 *
 *   node scripts/postman.mjs            Write the two files.
 *   node scripts/postman.mjs --check    Exit 1 when a file is out of date.
 *   node scripts/postman.mjs --ingest-only --out <file>
 *                                       Write a collection with the ingest
 *                                       folder only (the protocol repo).
 *
 * The files hold no key and no token. Each secret variable is empty.
 */
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export const REST_SPEC = 'docs/api/openapi.json';
export const INGEST_SPEC = 'docs/api/ingest-v1.openapi.json';
export const COLLECTION = 'docs/api/mothtrap.postman_collection.json';
export const ENVIRONMENT = 'docs/api/mothtrap.postman_environment.json';

/** The port of the container and of the installer (INSTALL.md). */
export const BASE_URL = 'http://localhost:8080';

const SCHEMA =
    'https://schema.getpostman.com/json/collection/v2.1.0/collection.json';
const REST_PREFIX = '/api/v1';
const INGEST_PREFIX = '/api/ingest/v1';
const METHODS = ['get', 'post', 'put', 'patch', 'delete', 'options', 'head'];

/** The variables of the collection and of the environment. */
export const VARIABLES = [
    {
        key: 'baseUrl',
        value: BASE_URL,
        description: 'The URL of the instance, with no end slash.',
    },
    {
        key: 'apiToken',
        value: '',
        secret: true,
        description: 'An API token. Create it with `mothtrap token:create`.',
    },
    {
        key: 'serverKey',
        value: '',
        secret: true,
        description:
            'The server key of a project (`mts_...`). The Keys page of the project shows it one time.',
    },
    {
        key: 'browserKey',
        value: '',
        description:
            'The browser key of a project (`mtp_...`). It is public. The Keys page of the project shows it.',
    },
];

function bearer(variable) {
    return {
        type: 'bearer',
        bearer: [{ key: 'token', value: `{{${variable}}}`, type: 'string' }],
    };
}

const NO_AUTH = { type: 'noauth' };

function readJson(file) {
    return JSON.parse(readFileSync(path.join(ROOT, file), 'utf8'));
}

/** Each operation of a document, in the order of its paths. */
function operations(document) {
    const list = [];

    for (const [route, item] of Object.entries(document.paths)) {
        for (const method of METHODS) {
            if (item[method]) {
                list.push({
                    route,
                    method,
                    operation: item[method],
                    shared: item.parameters ?? [],
                });
            }
        }
    }

    return list;
}

/** Follows a local `$ref` such as `#/components/parameters/Cursor`. */
function resolve(document, node) {
    if (!node?.$ref?.startsWith('#/')) {
        return node;
    }

    return node.$ref
        .slice(2)
        .split('/')
        .reduce((value, key) => value?.[key], document);
}

/** The value of a parameter in the collection. */
function parameterValue(parameter) {
    const schema = parameter.schema ?? {};
    const value =
        parameter.example ??
        schema.example ??
        schema.examples?.[0] ??
        schema.default ??
        (schema.type === 'integer' ? 1 : '');

    return String(value);
}

/** The example body of an operation. The spec must give one. */
function exampleBody(document, operation, label) {
    const requestBody = resolve(document, operation.requestBody);

    if (!requestBody) {
        return undefined;
    }

    const form = requestBody.content?.['multipart/form-data'];

    if (form && !requestBody.content?.['application/json']) {
        if (form.example === undefined) {
            throw new Error(
                `${label} has a request body with no example. Add "example" to its multipart/form-data content.`,
            );
        }

        return {
            multipart: form.example,
            schema: resolve(document, form.schema),
        };
    }

    const media = requestBody.content?.['application/json'];
    const example =
        media?.example ?? Object.values(media?.examples ?? {})[0]?.value;

    if (example === undefined) {
        throw new Error(
            `${label} has a request body with no example. Add "example" to its application/json content.`,
        );
    }

    return example;
}

/**
 * A `multipart/form-data` body. A field of the schema with `format: binary`
 * items or `format: binary` is a file field with no file: the user picks the
 * file in Postman.
 */
function formBody({ multipart, schema }) {
    const properties = schema?.properties ?? {};
    const isFile = (property) =>
        property?.format === 'binary' || property?.items?.format === 'binary';

    return {
        mode: 'formdata',
        formdata: Object.entries(multipart).map(([key, value]) =>
            isFile(properties[key] ?? properties[key.replace(/\[\]$/, '')])
                ? { key, type: 'file', src: [], description: String(value) }
                : { key, type: 'text', value: String(value) },
        ),
    };
}

function jsonBody(value) {
    return {
        mode: 'raw',
        raw: JSON.stringify(value, null, 4),
        options: { raw: { language: 'json' } },
    };
}

/**
 * A Postman URL. `{name}` in the route becomes the Postman path variable
 * `:name`. A query parameter with `disabled: true` is in the list, but the
 * request does not send it until the user turns it on.
 */
function url(prefix, route, parameters = [], query = []) {
    const segments = `${prefix}${route}`
        .split('/')
        .filter(Boolean)
        .map((segment) => segment.replace(/^\{(.+)\}$/, ':$1'));
    const on = query.filter((parameter) => !parameter.disabled);
    const search = on.length
        ? `?${on.map(({ key, value }) => `${key}=${value}`).join('&')}`
        : '';
    const result = {
        raw: `{{baseUrl}}/${segments.join('/')}${search}`,
        host: ['{{baseUrl}}'],
        path: segments,
    };

    if (query.length) {
        result.query = query;
    }

    const variables = parameters
        .filter((parameter) => parameter.in === 'path')
        .map((parameter) => ({
            key: parameter.name,
            value: parameterValue(parameter),
            description: parameter.description ?? '',
        }));

    if (variables.length) {
        result.variable = variables;
    }

    return result;
}

function header(key, value, extra = {}) {
    return { key, value, ...extra };
}

/** One request of the REST folder. */
function restRequest(document, { route, method, operation, shared }) {
    const label = `${method.toUpperCase()} ${REST_PREFIX}${route}`;
    const parameters = [...shared, ...(operation.parameters ?? [])].map(
        (parameter) => resolve(document, parameter),
    );
    const query = parameters
        .filter((parameter) => parameter.in === 'query')
        .map((parameter) => ({
            key: parameter.name,
            value: parameterValue(parameter),
            description: parameter.description ?? '',
            disabled: true,
        }));
    const body = exampleBody(document, operation, label);
    const headers = [header('Accept', 'application/json')];

    if (body !== undefined && body.multipart === undefined) {
        headers.push(header('Content-Type', 'application/json'));
    }

    const request = {
        method: method.toUpperCase(),
        header: headers,
        url: url(REST_PREFIX, route, parameters, query),
        description: [
            operation.description,
            `\`${label}\` (${operation.operationId}).`,
        ]
            .filter(Boolean)
            .join('\n\n'),
    };

    if (body?.multipart !== undefined) {
        request.body = formBody(body);
    } else if (body !== undefined) {
        request.body = jsonBody(body);
    }

    // An operation with `security: []` needs no token, for example the device login.
    if (Array.isArray(operation.security) && operation.security.length === 0) {
        request.auth = NO_AUTH;
    }

    return { name: operation.summary || label, request, response: [] };
}

/** The REST folder: one subfolder for each tag, in the order of `tags`. */
export function restFolder(document) {
    const tags = (document.tags ?? []).map((tag) => tag.name);
    const all = operations(document);

    for (const { operation } of all) {
        const tag = operation.tags?.[0] ?? 'Other';

        if (!tags.includes(tag)) {
            tags.push(tag);
        }
    }

    const folders = tags.map((name) => ({
        name,
        description:
            document.tags?.find((tag) => tag.name === name)?.description ?? '',
        item: all
            .filter(
                ({ operation }) => (operation.tags?.[0] ?? 'Other') === name,
            )
            .map((entry) => restRequest(document, entry)),
    }));

    return {
        name: 'REST API v1',
        description: `${document.info.description}\n\nThe OpenAPI document: \`{{baseUrl}}/docs/api.json\`. Set \`apiToken\` to an API token.`,
        auth: bearer('apiToken'),
        item: folders.filter((folder) => folder.item.length),
    };
}

/**
 * The batch body of the ingest requests: the example of the spec, with a
 * new id and the time of the request on each send. A batch with the same
 * id again is a duplicate, and the worker drops it.
 */
function batchBody(example) {
    const batch = structuredClone(example);
    batch.sent_at = '{{$isoTimestamp}}';

    for (const item of batch.items) {
        item.id = '{{$guid}}';

        if (item.data?.timestamp) {
            item.data.timestamp = '{{$isoTimestamp}}';
        }
    }

    return batch;
}

/** The ingest folder. It uses the batch operation of the spec. */
export function ingestFolder(document) {
    const batch = document.paths['/batch']?.post;
    const preflight = document.paths['/batch']?.options;

    if (!batch || !preflight) {
        throw new Error(`${INGEST_SPEC} has no POST and OPTIONS for /batch.`);
    }

    const body = jsonBody(
        batchBody(exampleBody(document, batch, 'POST /batch')),
    );
    const deployExample =
        batch.requestBody?.content?.['application/json']?.examples?.deploy
            ?.value;

    if (deployExample === undefined) {
        throw new Error(
            `${INGEST_SPEC}: POST /batch has no "deploy" example. Add it to the examples of its application/json content.`,
        );
    }

    const deployBody = jsonBody(batchBody(deployExample));
    const protocol = header('Mothtrap-Protocol', '1.3');

    return {
        name: 'Ingest v1',
        description: `${document.info.description}\n\nThe OpenAPI document: \`{{baseUrl}}/docs/ingest-v1.json\`. Set \`serverKey\` and \`browserKey\` to the keys of a project. Each send gets a new item id (\`{{$guid}}\`) and the time of the send.`,
        auth: bearer('serverKey'),
        item: [
            {
                name: 'Send a batch with the server key',
                request: {
                    method: 'POST',
                    header: [
                        header('Content-Type', 'application/json'),
                        protocol,
                    ],
                    body,
                    url: url(INGEST_PREFIX, '/batch'),
                    description:
                        'A server SDK sends the server key in `Authorization: Bearer`. The key never goes in the query: the server answers `403 key_in_query`.',
                },
                response: [],
            },
            {
                name: 'Send a batch with the browser key in the query',
                request: {
                    auth: NO_AUTH,
                    method: 'POST',
                    header: [
                        header('Content-Type', 'text/plain;charset=UTF-8'),
                    ],
                    body: { ...body, options: { raw: { language: 'text' } } },
                    url: url(
                        INGEST_PREFIX,
                        '/batch',
                        [],
                        [
                            { key: 'key', value: '{{browserKey}}' },
                            { key: 'protocol', value: '1.3' },
                        ],
                    ),
                    description:
                        'A browser SDK can send the browser key in the query and the body as `text/plain`. Then the browser sends no CORS preflight. A server key in the query gets `403 key_in_query`.',
                },
                response: [],
            },
            {
                name: 'Send a deploy with the server key',
                request: {
                    method: 'POST',
                    header: [
                        header('Content-Type', 'application/json'),
                        protocol,
                    ],
                    body: deployBody,
                    url: url(INGEST_PREFIX, '/batch'),
                    description:
                        'A deploy script sends a `deploy` item after a release goes to an environment (protocol 1.2). Only a server key can send it: a browser key gets the item code `item_type_not_allowed`. Mothtrap writes the commit to the release, so the code links of its events use the commit.',
                },
                response: [],
            },
            {
                name: 'Send the CORS preflight',
                request: {
                    auth: NO_AUTH,
                    method: 'OPTIONS',
                    header: [
                        header('Origin', 'https://app.example.com'),
                        header('Access-Control-Request-Method', 'POST'),
                        header(
                            'Access-Control-Request-Headers',
                            'authorization, content-type, mothtrap-protocol',
                        ),
                    ],
                    url: url(INGEST_PREFIX, '/batch'),
                    description:
                        'A browser sends this request before a batch with an `Authorization` header, a JSON body or `Content-Encoding`. The server answers `204` with the CORS headers.',
                },
                response: [],
            },
            {
                name: 'Send a gzip batch (read the note)',
                request: {
                    method: 'POST',
                    header: [
                        header('Content-Type', 'application/json'),
                        protocol,
                        header('Content-Encoding', 'gzip', { disabled: true }),
                    ],
                    body,
                    url: url(INGEST_PREFIX, '/batch'),
                    description: [
                        'Postman cannot compress a request body. This request sends the body with no compression, and the `Content-Encoding` header is off. A body that does not decode gets `415 unsupported_encoding`.',
                        'A server SDK compresses a body larger than 1 KiB with `gzip`. `zstd` is the other value. To send a gzip body, use curl:',
                        "```\ngzip -c batch.json | curl {{baseUrl}}/api/ingest/v1/batch \\\n  -H \"Authorization: Bearer $MOTHTRAP_SERVER_KEY\" \\\n  -H 'Content-Type: application/json' \\\n  -H 'Content-Encoding: gzip' \\\n  -H 'Mothtrap-Protocol: 1.3' \\\n  --data-binary @-\n```",
                    ].join('\n\n'),
                },
                response: [],
            },
        ],
    };
}

function collectionVariables(baseUrl) {
    return VARIABLES.map(({ key, value, description }) => ({
        key,
        value: key === 'baseUrl' ? baseUrl : value,
        type: 'string',
        description,
    }));
}

/** The collection. `ingestOnly` gives the collection of the protocol repo. */
export function buildCollection({
    rest,
    ingest,
    ingestOnly = false,
    baseUrl = BASE_URL,
}) {
    const item = ingestOnly
        ? [ingestFolder(ingest)]
        : [restFolder(rest), ingestFolder(ingest)];

    return {
        info: {
            name: ingestOnly ? 'Mothtrap ingest v1' : 'Mothtrap',
            description: ingestOnly
                ? 'The ingest endpoint of the Mothtrap protocol v1. Set `baseUrl` to the URL of the server, and set `serverKey` and `browserKey` in an environment.'
                : `The REST API and the ingest endpoint of Mothtrap. \`scripts/postman.mjs\` makes this file from \`${REST_SPEC}\` and \`${INGEST_SPEC}\`. Do not change it by hand. Set \`baseUrl\` to the URL of the instance, and set the token and the keys in an environment.`,
            schema: SCHEMA,
        },
        item,
        variable: collectionVariables(baseUrl),
    };
}

/** The environment: the same variables. Each secret value is empty. */
export function buildEnvironment() {
    return {
        name: 'Mothtrap',
        values: VARIABLES.map(({ key, value, secret }) => ({
            key,
            value,
            type: secret ? 'secret' : 'default',
            enabled: true,
        })),
        _postman_variable_scope: 'environment',
    };
}

function text(value) {
    return `${JSON.stringify(value, null, 4)}\n`;
}

/** The files of this repo and their expected text. */
export function expectedFiles() {
    const specs = { rest: readJson(REST_SPEC), ingest: readJson(INGEST_SPEC) };

    return {
        [COLLECTION]: text(buildCollection(specs)),
        [ENVIRONMENT]: text(buildEnvironment()),
    };
}

function main(args) {
    if (args.includes('--ingest-only')) {
        const out = args[args.indexOf('--out') + 1];

        if (!args.includes('--out') || !out) {
            throw new Error('--ingest-only needs --out <file>.');
        }

        const collection = buildCollection({
            rest: readJson(REST_SPEC),
            ingest: readJson(INGEST_SPEC),
            ingestOnly: true,
        });
        writeFileSync(path.resolve(out), text(collection));
        console.log(`Wrote ${out}.`);

        return 0;
    }

    const files = expectedFiles();

    if (args.includes('--check')) {
        const stale = Object.entries(files).filter(([file, expected]) => {
            try {
                return readFileSync(path.join(ROOT, file), 'utf8') !== expected;
            } catch {
                return true;
            }
        });

        for (const [file] of stale) {
            console.error(`${file} is out of date. Run: npm run docs:postman`);
        }

        return stale.length ? 1 : 0;
    }

    for (const [file, expected] of Object.entries(files)) {
        writeFileSync(path.join(ROOT, file), expected);
        console.log(`Wrote ${file}.`);
    }

    return 0;
}

if (
    process.argv[1] &&
    path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
    process.exitCode = main(process.argv.slice(2));
}
