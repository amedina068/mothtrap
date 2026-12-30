import { asText } from '@/lib/format';
import type { IssueDetail } from '@/types/issues';

export type Row = [string, unknown];

export type ContextPart = {
    name: string;
    title: string;
    rows: Row[];
    /** False for a context of the app. Its name and its keys stay as sent. */
    known: boolean;
};

/** The contexts of the ingest protocol, with the words of the page. */
const TITLES = new Map([
    ['os', 'OS'],
    ['runtime', 'Runtime'],
    ['framework', 'Framework'],
    ['app', 'App'],
    ['browser', 'Browser'],
    ['device', 'Device'],
    ['job', 'Job'],
    ['command', 'Command'],
    ['schedule', 'Schedule'],
    ['trace', 'Trace'],
]);

const LABELS = new Map([
    ['id', 'ID'],
    ['name', 'Name'],
    ['email', 'Email'],
    ['username', 'Username'],
    ['ip_address', 'IP address'],
    ['version', 'Version'],
    ['build', 'Build'],
    ['kernel_version', 'Kernel version'],
    ['sapi', 'SAPI'],
    ['family', 'Family'],
    ['model', 'Model'],
    ['brand', 'Brand'],
    ['arch', 'Architecture'],
    ['route_name', 'Route name'],
    ['route_uri', 'Route'],
    ['action', 'Action'],
    ['component', 'Component'],
    ['lifecycle', 'Lifecycle'],
    ['lifecycle_hook', 'Lifecycle hook'],
    ['queue', 'Queue'],
    ['connection', 'Connection'],
    ['attempts', 'Attempt'],
    ['max_tries', 'Max tries'],
    ['exit_code', 'Exit code'],
    ['description', 'Description'],
    ['expression', 'Schedule'],
    ['start_time', 'Start time'],
    ['memory_bytes', 'Memory (bytes)'],
    ['trace_id', 'Trace ID'],
    ['span_id', 'Span ID'],
    ['parent_span_id', 'Parent span ID'],
    ['op', 'Operation'],
    ['status', 'Status'],
]);

const PRODUCTS = new Map([
    ['php', 'PHP'],
    ['laravel', 'Laravel'],
    ['symfony', 'Symfony'],
    ['vue', 'Vue'],
    ['react', 'React'],
    ['node', 'Node.js'],
    ['python', 'Python'],
    ['django', 'Django'],
    ['flask', 'Flask'],
    ['fastapi', 'FastAPI'],
    ['rust', 'Rust'],
    ['go', 'Go'],
]);

/** A key of a known object in words. An unknown key stays as it is. */
export function readableKey(key: string): string {
    return LABELS.get(key) ?? key;
}

export function readableRows(data: Record<string, unknown>): Row[] {
    return Object.entries(data).map(([key, value]) => [
        readableKey(key),
        value,
    ]);
}

function product(name: unknown, version: unknown): string {
    const text = asText(name) ?? '';

    return [PRODUCTS.get(text.toLowerCase()) ?? text, asText(version)]
        .filter(Boolean)
        .join(' ');
}

function present(rows: Row[]): Row[] {
    return rows.filter(([, value]) => asText(value) !== null);
}

/** The contexts whose keys go into the "Job" or the "Command" block. */
const TASK_CONTEXTS = ['job', 'command', 'schedule'];
/** The contexts whose name and version go into the runtime line. */
const RUNTIME_CONTEXTS = ['os', 'runtime', 'framework'];

/** The row that shows the same fact as a key of a context. */
const SAME_AS: Record<string, Record<string, string>> = {
    framework: {
        route_uri: 'Route',
        route_name: 'Route name',
        action: 'Action',
    },
    job: {
        name: 'Job',
        id: 'Job ID',
        queue: 'Queue',
        connection: 'Connection',
        attempts: 'Attempt',
        max_tries: 'Max tries',
    },
    command: { name: 'Command', exit_code: 'Exit code' },
    schedule: {
        command: 'Command',
        description: 'Command',
        expression: 'Schedule',
    },
};

export type EventContextData = {
    /** The rows of the route, for the "Request" block. */
    route: Row[];
    /** The job or the command. The name is null when the event has no name. */
    task: { title: string; name: string | null; rows: Row[] } | null;
    /** For example "Linux 6.8 · PHP 8.4.28 · Laravel 13.17.0". */
    runtime: string | null;
    /** The other facts of the system, the runtime and the framework. */
    facts: Row[];
    parts: ContextPart[];
    /** True when a block shows the value. */
    shows: (value: unknown) => boolean;
};

/**
 * Puts each fact of the contexts in one place. The server and the SDK can
 * send a fact two times, for example the route in `laravel` and in
 * `framework`. A key of a context is left out only when a block above shows
 * the same value. Each other key, and each unknown context, still shows.
 */
export function eventContext(detail: IssueDetail): EventContextData {
    const contexts = detail.contexts ?? {};
    const laravel = detail.laravel;
    const field = (context: string, key: string) => contexts[context]?.[key];
    // An app can also name its own context `job`. With no key of the SDKs, it
    // shows with its own name, as each unknown context.
    const tasks = TASK_CONTEXTS.filter((name) =>
        Object.keys(SAME_AS[name]).some(
            (key) => asText(field(name, key)) !== null,
        ),
    );

    const route = present([
        ['Route', laravel?.route?.uri ?? field('framework', 'route_uri')],
        [
            'Route name',
            laravel?.route?.name ?? field('framework', 'route_name'),
        ],
        ['Action', laravel?.route?.action ?? field('framework', 'action')],
    ]);

    // The rows of the contexts, for an event of another framework.
    const queueJob = laravel?.queue_job ?? {
        job: field('job', 'name'),
        queue: field('job', 'queue'),
        connection: field('job', 'connection'),
        attempts: field('job', 'attempts'),
        max_tries: field('job', 'max_tries'),
        message_id: field('job', 'id'),
    };
    const command: Record<string, unknown> = laravel?.command ?? {
        name: field('command', 'name'),
        exit_code: field('command', 'exit_code'),
    };
    const jobRows = present([
        ['Job', queueJob.job],
        ['Queue', queueJob.queue],
        ['Connection', queueJob.connection],
        ['Attempt', queueJob.attempts],
        ['Max tries', queueJob.max_tries],
        ['Job ID', queueJob.message_id],
    ]);
    const taskRows = [
        ...jobRows,
        ...present([
            ['Command', command.name],
            ['Input', command.input],
            ['Exit code', command.exit_code],
            ['Scheduled', command.scheduled ? 'Yes' : null],
            ['Schedule', command.expression],
        ]),
    ];

    // Laravel gives the route with no first slash. The block adds it.
    const text = (value: unknown) => (asText(value) ?? '').replace(/^\//, '');
    const blocks = [...route, ...taskRows];
    const shown = new Map(blocks.map(([label, value]) => [label, text(value)]));
    const others = (name: string, hidden: string[] = []): Row[] =>
        Object.entries(contexts[name] ?? {})
            .filter(([key, value]) => {
                const row = SAME_AS[name]?.[key];

                return (
                    !hidden.includes(key) &&
                    asText(value) !== null &&
                    !(row && shown.get(row) === text(value))
                );
            })
            .map(([key, value]) => [readableKey(key), value]);

    taskRows.push(...tasks.flatMap((name) => others(name)));

    const line: string[] = [];
    const facts: Row[] = [];

    for (const name of RUNTIME_CONTEXTS) {
        const context = contexts[name];

        if (asText(context?.name)) {
            line.push(product(context.name, context.version));
            facts.push(...others(name, ['name', 'version']));
        } else {
            facts.push(
                ...others(name).map(([label, value]): Row => [
                    label === 'Version' ? `${TITLES.get(name)} version` : label,
                    value,
                ]),
            );
        }
    }

    // The stored events of the old SDKs have no framework context.
    if (laravel?.versions.php && !asText(field('runtime', 'name'))) {
        line.push(product('php', laravel.versions.php));
    }

    if (laravel?.versions.laravel && !asText(field('framework', 'name'))) {
        line.push(product('laravel', laravel.versions.laravel));
    }

    const parts = Object.keys(contexts)
        .filter(
            (name) => !tasks.includes(name) && !RUNTIME_CONTEXTS.includes(name),
        )
        .map((name): ContextPart => {
            const known = TITLES.has(name) && !TASK_CONTEXTS.includes(name);

            return {
                name,
                title: (known && TITLES.get(name)) || name,
                rows: known
                    ? others(name)
                    : Object.entries(contexts[name] ?? {}),
                known,
            };
        })
        .filter((part) => part.rows.length > 0);

    const job = asText(queueJob.job);
    const name = job ?? asText(command.name);

    return {
        route,
        task:
            taskRows.length > 0
                ? {
                      title:
                          job || (!name && jobRows.length > 0)
                              ? 'Job'
                              : 'Command',
                      name,
                      rows: taskRows,
                  }
                : null,
        runtime: line.join(' · ') || null,
        facts,
        parts,
        shows: (value) => blocks.some(([, row]) => text(row) === text(value)),
    };
}
