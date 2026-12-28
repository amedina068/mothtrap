/**
 * The identity provider of the single sign-on tests. It listens on
 * 127.0.0.1 and takes the port as its argument. It has no user list: the
 * login page asks for an email, and the subject comes from the email. An
 * email that starts with "unverified" gives `email_verified: false`.
 *
 * It checks what a real provider checks: the client, the redirect URI and
 * the PKCE verifier. Each code works one time. The ID token has no real
 * signature, because the app gets it from the token endpoint.
 */
import { createHash, randomUUID } from 'node:crypto';
import { createServer } from 'node:http';

const port = Number(process.argv[2]);
const issuer = `http://127.0.0.1:${port}`;
const client = { id: 'mothtrap-e2e', secret: 'e2e-client-secret' };
const codes = new Map();

const escape = (text) =>
    String(text).replace(/[&<>"]/g, (char) => `&#${char.charCodeAt(0)};`);

function loginPage(query) {
    const hidden = [...query]
        .map(
            ([name, value]) =>
                `<input type="hidden" name="${escape(name)}" value="${escape(value)}">`,
        )
        .join('');

    return `<!doctype html><html lang="en"><title>Test provider</title>
<h1>Test provider</h1><p id="prompt">${escape(query.get('prompt') ?? 'none')}</p>
<form method="post" action="/authorize">${hidden}
<label>Email <input name="login_email" type="email"></label>
<button name="answer" value="yes">Log in</button>
<button name="answer" value="no">Cancel</button></form></html>`;
}

function back(form, values) {
    const url = new URL(form.get('redirect_uri'));

    for (const [name, value] of Object.entries(values)) {
        url.searchParams.set(name, value);
    }

    return { status: 303, headers: { location: url.toString() } };
}

function authorize(form) {
    const state = form.get('state');

    if (form.get('answer') !== 'yes') {
        return back(form, { error: 'access_denied', state });
    }

    const code = randomUUID();
    const email = form.get('login_email');
    codes.set(code, {
        challenge: form.get('code_challenge'),
        redirectUri: form.get('redirect_uri'),
        claims: {
            iss: issuer,
            aud: client.id,
            sub: `subject-of-${email}`,
            nonce: form.get('nonce'),
            auth_time: Math.floor(Date.now() / 1000),
            email,
            email_verified: !email.startsWith('unverified'),
            name: email.split('@')[0],
        },
    });

    return back(form, { code, state });
}

/** The client of the token request. A request with the secret in two places is wrong (RFC 6749). */
function isClient(form, authorization) {
    const expected = Buffer.from(
        `${encodeURIComponent(client.id)}:${encodeURIComponent(client.secret)}`,
    ).toString('base64');

    return (
        authorization === `Basic ${expected}` &&
        !form.has('client_id') &&
        !form.has('client_secret')
    );
}

function token(form, authorization) {
    const code = codes.get(form.get('code'));
    codes.delete(form.get('code'));
    const challenge = createHash('sha256')
        .update(form.get('code_verifier') ?? '')
        .digest('base64url');

    if (!isClient(form, authorization)) {
        return json({ error: 'invalid_client' }, 401);
    }

    if (
        code?.challenge !== challenge ||
        code.redirectUri !== form.get('redirect_uri')
    ) {
        return json({ error: 'invalid_grant' }, 400);
    }

    const now = Math.floor(Date.now() / 1000);
    const part = (value) =>
        Buffer.from(JSON.stringify(value)).toString('base64url');

    return json({
        access_token: randomUUID(),
        token_type: 'Bearer',
        id_token: [
            part({ alg: 'RS256' }),
            part({ ...code.claims, iat: now, exp: now + 300 }),
            'no-signature',
        ].join('.'),
    });
}

function json(body, status = 200) {
    return {
        status,
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify(body),
    };
}

function answer(method, url, form, authorization) {
    switch (`${method} ${url.pathname}`) {
        case 'GET /.well-known/openid-configuration':
            return json({
                issuer,
                authorization_endpoint: `${issuer}/authorize`,
                token_endpoint: `${issuer}/token`,
                token_endpoint_auth_methods_supported: [
                    'client_secret_post',
                    'client_secret_basic',
                ],
            });
        case 'GET /authorize':
            return {
                status: 200,
                headers: { 'content-type': 'text/html' },
                body: loginPage(url.searchParams),
            };
        case 'POST /authorize':
            return authorize(form);
        case 'POST /token':
            return token(form, authorization);
        default:
            return { status: 404, headers: {} };
    }
}

createServer(async (request, response) => {
    const chunks = [];

    for await (const chunk of request) {
        chunks.push(chunk);
    }

    const { status, headers, body } = answer(
        request.method,
        new URL(request.url, issuer),
        new URLSearchParams(Buffer.concat(chunks).toString()),
        request.headers.authorization,
    );
    response.writeHead(status, headers).end(body);
}).listen(port, '127.0.0.1');
