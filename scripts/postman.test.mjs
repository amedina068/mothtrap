import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

import {
    COLLECTION,
    ENVIRONMENT,
    INGEST_SPEC,
    REST_SPEC,
    VARIABLES,
    buildCollection,
    expectedFiles,
} from './postman.mjs';

const root = path.resolve(import.meta.dirname, '..');
const read = (file) => readFileSync(path.join(root, file), 'utf8');
const json = (file) => JSON.parse(read(file));

/** Each request of a collection, with the folders flattened. */
function requests(items) {
    return items.flatMap((item) =>
        item.item ? requests(item.item) : [item.request],
    );
}

/** `GET /api/v1/projects/{project}` for each request. */
function pairs(items) {
    return new Set(
        requests(items).map(
            ({ method, url }) =>
                `${method} /${url.path.map((part) => part.replace(/^:(.+)$/, '{$1}')).join('/')}`,
        ),
    );
}

function specPairs(file, prefix) {
    const document = json(file);

    return new Set(
        Object.entries(document.paths).flatMap(([route, item]) =>
            Object.keys(item)
                .filter((key) => key !== 'parameters')
                .map((method) => `${method.toUpperCase()} ${prefix}${route}`),
        ),
    );
}

describe('the Postman files', () => {
    it('are the output of the generator for the OpenAPI files', () => {
        // Run `npm run docs:postman` after a change of an OpenAPI file.
        for (const [file, expected] of Object.entries(expectedFiles())) {
            expect(read(file), file).toBe(expected);
        }
    });

    it('have one request for each operation of the two OpenAPI files', () => {
        const collection = json(COLLECTION);
        const [rest, ingest] = collection.item;

        expect(rest.name).toBe('REST API v1');
        expect(ingest.name).toBe('Ingest v1');
        expect(pairs(rest.item)).toEqual(specPairs(REST_SPEC, '/api/v1'));
        expect(pairs(ingest.item)).toEqual(
            specPairs(INGEST_SPEC, '/api/ingest/v1'),
        );
        expect(requests(rest.item)).toHaveLength(specPairs(REST_SPEC, '').size);
    });

    it('hold no key and no token', () => {
        const collection = json(COLLECTION);
        const environment = json(ENVIRONMENT);
        const text = read(COLLECTION) + read(ENVIRONMENT);

        expect(text).not.toMatch(/(?:mt|rb)[sp]_[0-9a-f]{32}/);

        for (const variables of [collection.variable, environment.values]) {
            expect(variables.map(({ key }) => key)).toEqual(
                VARIABLES.map(({ key }) => key),
            );

            for (const { key, value } of variables) {
                expect(value, key).toBe(
                    key === 'baseUrl' ? 'http://localhost:8080' : '',
                );
            }
        }
    });

    it('send the token and the keys from the variables', () => {
        const [rest, ingest] = json(COLLECTION).item;

        expect(rest.auth.bearer[0].value).toBe('{{apiToken}}');
        expect(ingest.auth.bearer[0].value).toBe('{{serverKey}}');

        const browser = ingest.item.find(({ request }) =>
            request.url.query?.some(({ key }) => key === 'key'),
        ).request;
        expect(browser.auth).toEqual({ type: 'noauth' });
        expect(browser.url.raw).toContain('key={{browserKey}}');
    });

    it('sends no token to the device login routes', () => {
        const [rest] = json(COLLECTION).item;
        const auth = requests(rest.item).filter(
            ({ url }) => url.path.at(-2) === 'auth',
        );

        expect(auth.map(({ url }) => url.path.at(-1)).sort()).toEqual([
            'device',
            'token',
        ]);
        for (const request of auth) {
            expect(request.auth).toEqual({ type: 'noauth' });
        }

        const me = requests(rest.item).find(
            ({ url }) => url.path.at(-1) === 'me',
        );
        expect(me.auth).toBeUndefined();
    });

    it('fails when a request body of the spec has no example', () => {
        const rest = json(REST_SPEC);
        delete rest.paths['/projects'].post.requestBody.content[
            'application/json'
        ].example;

        expect(() =>
            buildCollection({ rest, ingest: json(INGEST_SPEC) }),
        ).toThrow('POST /api/v1/projects has a request body with no example');
    });

    it('sends the source map upload as a form with a file field', () => {
        const [rest] = json(COLLECTION).item;
        const upload = requests(rest.item).find(
            ({ method, url }) =>
                method === 'POST' && url.path.at(-1) === 'source-maps',
        );

        expect(upload.body.mode).toBe('formdata');
        expect(upload.body.formdata).toContainEqual(
            expect.objectContaining({ key: 'files[]', type: 'file' }),
        );
        expect(upload.body.formdata).toContainEqual(
            expect.objectContaining({ key: 'release', type: 'text' }),
        );
        expect(upload.header.map(({ key }) => key)).not.toContain(
            'Content-Type',
        );
    });

    it('can give the ingest folder alone', () => {
        const collection = buildCollection({
            rest: json(REST_SPEC),
            ingest: json(INGEST_SPEC),
            ingestOnly: true,
        });

        expect(collection.item.map(({ name }) => name)).toEqual(['Ingest v1']);
    });
});
