import fs from 'node:fs';
import path from 'node:path';

/**
 * The three app servers of the e2e run. `main` serves the seeded demo data
 * (`mothtrap e2e:seed`). `firstRun` is a new instance with an empty
 * database, for the first-run journey (`mothtrap e2e:first-run fresh`).
 * `sso` has the demo data in a database of its own, and single sign-on
 * with the test provider of `oidc-provider.mjs`. `main` uses E2E_PORT
 * (default 8765), `firstRun` uses E2E_PORT + 1, `sso` uses E2E_PORT + 2, and
 * the provider uses E2E_PORT + 3.
 *
 * E2E_BINARY is the app binary. The default is target/debug/mothtrap, so
 * run `cargo build` first. CI passes the binary of its build job.
 *
 * The default database is SQLite in tests/e2e/.state. For Postgres, set
 * E2E_DB_CONNECTION=pgsql and the E2E_DB_* values. The other servers use
 * a database with the suffix `_first_run` or `_sso`.
 *
 * Each server needs no other service: the cache, the sessions and the
 * queue use the database, and the mail goes to the log. The seed writes
 * the login links and the reset tokens to the cache, so the seed and the
 * server use the same database cache. APP_KEY is a fixed test key: the
 * seed encrypts the two-factor secrets with it.
 */
type Suffix = '' | '_first_run' | '_sso';

const connection = process.env.E2E_DB_CONNECTION ?? 'sqlite';
const mainPort = Number(process.env.E2E_PORT ?? 8765);

export const binary = process.env.E2E_BINARY ?? 'target/debug/mothtrap';

/** A fixed key for the e2e servers only. Never use it in production. */
const APP_KEY = 'base64:ZTJlLXRlc3Qta2V5LW9ubHktZm9yLXBsYXl3cmlnaHQ=';

/** The folder of the e2e databases, the spools and the state files. */
const stateDir = path.resolve('tests/e2e/.state');

/**
 * The app opens its database before the seed command runs, and SQLite
 * cannot make a file in a folder that does not exist. A new checkout, for
 * example in CI, has no state folder, so make the folder and the file here.
 */
function sqliteFile(suffix: Suffix): string {
    const file = path.join(stateDir, `e2e${suffix}.sqlite`);

    fs.mkdirSync(stateDir, { recursive: true });
    fs.closeSync(fs.openSync(file, 'a'));

    return file;
}

function database(suffix: Suffix): Record<string, string> {
    if (connection === 'sqlite') {
        return {
            DB_CONNECTION: 'sqlite',
            DB_DATABASE: sqliteFile(suffix),
        };
    }

    const base = process.env.E2E_DB_DATABASE ?? 'mothtrap_e2e';

    return {
        DB_CONNECTION: connection,
        DB_HOST: process.env.E2E_DB_HOST ?? '127.0.0.1',
        DB_PORT: process.env.E2E_DB_PORT ?? '5432',
        DB_DATABASE: `${base}${suffix}`,
        DB_USERNAME: process.env.E2E_DB_USERNAME ?? 'postgres',
        DB_PASSWORD: process.env.E2E_DB_PASSWORD ?? 'postgres',
    };
}

function server(port: number, suffix: Suffix) {
    const url = `http://127.0.0.1:${port}`;
    const name = { '': 'main', _first_run: 'first-run', _sso: 'sso' }[suffix];

    return {
        port,
        url,
        env: {
            ...database(suffix),
            MOTHTRAP_E2E: '1',
            APP_ENV: 'local',
            APP_DEBUG: 'false',
            APP_KEY,
            APP_URL: url,
            SERVER_HOST: '127.0.0.1',
            SERVER_PORT: String(port),
            CACHE_STORE: 'database',
            SESSION_DRIVER: 'database',
            QUEUE_CONNECTION: 'database',
            MAIL_MAILER: 'log',
            // A debug build hashes a bcrypt password with cost 12 in seconds.
            // Cost 4 keeps the seed and each login fast.
            BCRYPT_ROUNDS: '4',
            LOG_CHANNEL: 'stderr',
            LOG_LEVEL: 'warn',
            MOTHTRAP_SPOOL_DIR: path.resolve(`tests/e2e/.state/spool-${name}`),
            MOTHTRAP_SETUP_NONCE_FILE: path.resolve(
                `tests/e2e/.state/setup_nonce-${name}`,
            ),
        },
    };
}

/** Its journey sends an alert to a webhook on a private address. */
function firstRunServer() {
    const { env, ...rest } = server(mainPort + 1, '_first_run');

    return {
        ...rest,
        env: { ...env, MOTHTRAP_ALLOW_PRIVATE_WEBHOOKS: 'true' },
    };
}

/** The test provider of single sign-on. */
export const provider = {
    port: mainPort + 3,
    url: `http://127.0.0.1:${mainPort + 3}`,
};

function ssoServer() {
    const { env, ...rest } = server(mainPort + 2, '_sso');

    return {
        ...rest,
        env: {
            ...env,
            // The seed writes its fixtures here, not over those of `main`.
            MOTHTRAP_E2E_STATE_DIR: path.join(stateDir, 'sso'),
            OIDC_ISSUER: provider.url,
            OIDC_CLIENT_ID: 'mothtrap-e2e',
            OIDC_CLIENT_SECRET: 'e2e-client-secret',
            OIDC_ALLOWED_DOMAINS: 'allowed.example.com',
        },
    };
}

export const servers = {
    main: server(mainPort, ''),
    firstRun: firstRunServer(),
    sso: ssoServer(),
};
