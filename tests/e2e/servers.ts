import path from 'node:path';

/**
 * The two app servers of the e2e run. `main` serves the seeded demo data
 * (tests/e2e/seed.php). `firstRun` is a new instance with an empty
 * database, for the first-run journey (tests/e2e/first-run.php).
 * `main` uses E2E_PORT (default 8765), and `firstRun` uses E2E_PORT + 1.
 *
 * The default database is SQLite in tests/e2e/.state. CI uses Postgres:
 * set E2E_DB_CONNECTION=pgsql and the E2E_DB_* values. The first-run
 * server uses a second database with the suffix `_first_run`.
 */
const connection = process.env.E2E_DB_CONNECTION ?? 'sqlite';
const mainPort = Number(process.env.E2E_PORT ?? 8765);

function database(suffix: '' | '_first_run'): Record<string, string> {
    if (connection === 'sqlite') {
        return {
            DB_CONNECTION: 'sqlite',
            DB_DATABASE: path.resolve(`tests/e2e/.state/e2e${suffix}.sqlite`),
        };
    }

    const base = process.env.E2E_DB_DATABASE ?? 'rustybar_e2e';

    return {
        DB_CONNECTION: connection,
        DB_HOST: process.env.E2E_DB_HOST ?? '127.0.0.1',
        DB_PORT: process.env.E2E_DB_PORT ?? '5432',
        DB_DATABASE: `${base}${suffix}`,
        DB_USERNAME: process.env.E2E_DB_USERNAME ?? 'postgres',
        DB_PASSWORD: process.env.E2E_DB_PASSWORD ?? 'postgres',
    };
}

function server(port: number, suffix: '' | '_first_run') {
    const url = `http://127.0.0.1:${port}`;

    return {
        port,
        url,
        env: { ...database(suffix), RUSTYBAR_E2E: '1', APP_URL: url },
    };
}

export const servers = {
    main: server(mainPort, ''),
    firstRun: server(mainPort + 1, '_first_run'),
};
