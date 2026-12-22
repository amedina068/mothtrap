import { KeyValueTable } from '@/components/common/KeyValueTable';
import { DeferredSection } from '@/components/issues/detail/DeferredSection';
import { SafeLink } from '@/components/issues/detail/SafeLink';
import type { LaravelInfo } from '@/types/issues';

const TITLES: Record<string, string> = {
    queue_job: 'Laravel queue job',
    command: 'Laravel Artisan command',
    route: 'Laravel HTTP route',
};

/** The rows of the panel, in the order of the old page. */
export function laravelRows(laravel: LaravelInfo): [string, unknown][] {
    const rows: [string, unknown][] = [];
    const add = (label: string, value: unknown) => {
        if (value !== null && value !== undefined && value !== '') {
            rows.push([label, value]);
        }
    };

    if (laravel.queue_job) {
        add('Job', laravel.queue_job.job);
        add('Queue', laravel.queue_job.queue);
        add('Connection', laravel.queue_job.connection);
        add('Attempt', laravel.queue_job.attempts);
        add('Max tries', laravel.queue_job.max_tries);
        add('Message id', laravel.queue_job.message_id);
    }

    if (laravel.command) {
        add('Command', laravel.command.name);
        add('Input', laravel.command.input);
        add('Exit code', laravel.command.exit_code);
        add('Scheduled', laravel.command.scheduled ? 'Yes' : null);
        add('Schedule', laravel.command.expression);
    }

    if (laravel.route) {
        add('Method', laravel.route.method);
        add('Route', laravel.route.uri);
        add('Name', laravel.route.name);
        add('Action', laravel.route.action);

        if (laravel.route.url) {
            add('URL', <SafeLink key="url" href={laravel.route.url} />);
        }
    }

    const versions = [
        laravel.versions.laravel && `Laravel ${laravel.versions.laravel}`,
        laravel.versions.php && `PHP ${laravel.versions.php}`,
        laravel.versions.sdk,
    ].filter(Boolean);
    add('Versions', versions.join(', '));

    return rows;
}

/** The route, the queue job or the Artisan command of a Laravel event. */
export function LaravelPanel({ laravel }: { laravel: LaravelInfo | null }) {
    if (laravel === null) {
        return null;
    }

    const rows = laravelRows(laravel);

    if (rows.length === 0) {
        return null;
    }

    return (
        <DeferredSection
            title={TITLES[laravel.kind ?? ''] ?? 'Laravel'}
            errorTitle="The Laravel context did not show."
        >
            {() => <KeyValueTable plainKeys data={rows} />}
        </DeferredSection>
    );
}
