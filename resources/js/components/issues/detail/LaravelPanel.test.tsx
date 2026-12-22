import { describe, expect, it } from 'vitest';

import { laravelRows } from '@/components/issues/detail/LaravelPanel';
import type { LaravelInfo } from '@/types/issues';

const versions = {
    laravel: '13.17.0',
    php: '8.4.28',
    sdk: 'mothtrap.php.laravel 0.3.0',
};

describe('laravelRows', () => {
    it('lists the queue job of a Mothtrap event with its max tries', () => {
        const laravel: LaravelInfo = {
            kind: 'queue_job',
            route: null,
            queue_job: {
                job: 'App\\Jobs\\SendInvoiceEmail',
                queue: 'emails',
                connection: 'redis',
                attempts: 3,
                max_tries: 3,
                message_id: '5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b',
            },
            command: { name: 'queue:work' },
            versions,
        };

        expect(laravelRows(laravel)).toEqual([
            ['Job', 'App\\Jobs\\SendInvoiceEmail'],
            ['Queue', 'emails'],
            ['Connection', 'redis'],
            ['Attempt', 3],
            ['Max tries', 3],
            ['Message id', '5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b'],
            ['Command', 'queue:work'],
            [
                'Versions',
                'Laravel 13.17.0, PHP 8.4.28, mothtrap.php.laravel 0.3.0',
            ],
        ]);
    });

    it('lists the cron expression of a scheduled task', () => {
        const laravel: LaravelInfo = {
            kind: 'command',
            route: null,
            queue_job: null,
            command: {
                name: "'/usr/bin/php' 'artisan' reports:send",
                scheduled: true,
                expression: '0 * * * *',
            },
            versions: { laravel: '13.17.0', php: null, sdk: null },
        };

        expect(laravelRows(laravel)).toEqual([
            ['Command', "'/usr/bin/php' 'artisan' reports:send"],
            ['Scheduled', 'Yes'],
            ['Schedule', '0 * * * *'],
            ['Versions', 'Laravel 13.17.0'],
        ]);
    });

    it('keeps the rows of a stored Sentry job with no max tries', () => {
        const laravel: LaravelInfo = {
            kind: 'queue_job',
            route: null,
            queue_job: { job: 'App\\Jobs\\SendInvoiceEmail', attempts: 1 },
            command: null,
            versions: { laravel: 'v13.17.0', php: null, sdk: null },
        };

        expect(laravelRows(laravel)).toEqual([
            ['Job', 'App\\Jobs\\SendInvoiceEmail'],
            ['Attempt', 1],
            ['Versions', 'Laravel v13.17.0'],
        ]);
    });
});
