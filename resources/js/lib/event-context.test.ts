import { describe, expect, it } from 'vitest';

import { eventContext } from '@/lib/event-context';
import type { IssueDetail } from '@/types/issues';

function detail(overrides: Partial<IssueDetail>): IssueDetail {
    return { contexts: {}, laravel: null, ...overrides } as IssueDetail;
}

const versions = { laravel: '13.17.0', php: '8.4.28', sdk: 'sdk 1' };

describe('eventContext', () => {
    it('shows the route one time, in the rows of the request', () => {
        const context = eventContext(
            detail({
                contexts: {
                    os: {
                        name: 'Linux',
                        version: '6.8',
                        kernel_version: '6.8.0-45',
                    },
                    runtime: {
                        name: 'php',
                        version: '8.4.28',
                        sapi: 'fpm-fcgi',
                    },
                    framework: {
                        name: 'laravel',
                        version: '13.17.0',
                        route_name: 'checkout.store',
                        route_uri: 'checkout/{order}',
                        action: 'CheckoutController@store',
                    },
                },
                laravel: {
                    kind: 'route',
                    route: {
                        method: 'POST',
                        uri: '/checkout/{order}',
                        name: 'checkout.store',
                        action: 'CheckoutController@store',
                        url: 'https://shop.example.com/checkout/7',
                    },
                    queue_job: null,
                    command: null,
                    versions,
                },
            }),
        );

        expect(context.route).toEqual([
            ['Route', '/checkout/{order}'],
            ['Route name', 'checkout.store'],
            ['Action', 'CheckoutController@store'],
        ]);
        expect(context.runtime).toBe(
            'Linux 6.8 · PHP 8.4.28 · Laravel 13.17.0',
        );
        expect(context.facts).toEqual([
            ['Kernel version', '6.8.0-45'],
            ['SAPI', 'fpm-fcgi'],
        ]);
        expect(context.parts).toEqual([]);
        expect(context.task).toBeNull();
    });

    it.each([
        ['rust', 'Rust'],
        ['go', 'Go'],
    ])('names the runtime of a %s event', (name, label) => {
        const context = eventContext(
            detail({ contexts: { runtime: { name, version: '1.99.0' } } }),
        );

        expect(context.runtime).toBe(`${label} 1.99.0`);
    });

    it('shows the queue job one time, with each other key that the SDK sent', () => {
        const context = eventContext(
            detail({
                contexts: {
                    job: {
                        name: 'App\\Jobs\\SyncInventory',
                        id: 'a1',
                        queue: 'inventory',
                        attempts: 3,
                        max_tries: 3,
                        timeout: 60,
                    },
                    command: { name: 'queue:work' },
                },
                laravel: {
                    kind: 'queue_job',
                    route: null,
                    queue_job: {
                        job: 'App\\Jobs\\SyncInventory',
                        queue: 'inventory',
                        attempts: 3,
                        max_tries: 3,
                        message_id: 'a1',
                    },
                    command: { name: 'queue:work' },
                    versions: { laravel: null, php: null, sdk: null },
                },
            }),
        );

        expect(context.task).toEqual({
            title: 'Job',
            name: 'App\\Jobs\\SyncInventory',
            rows: [
                ['Job', 'App\\Jobs\\SyncInventory'],
                ['Queue', 'inventory'],
                ['Attempt', 3],
                ['Max tries', 3],
                ['Job ID', 'a1'],
                ['Command', 'queue:work'],
                ['timeout', 60],
            ],
        });
        expect(context.parts).toEqual([]);
    });

    it('shows a job of another framework from its context', () => {
        const context = eventContext(
            detail({
                contexts: { job: { name: 'shop.tasks.charge', id: 'b2' } },
            }),
        );

        expect(context.task).toEqual({
            title: 'Job',
            name: 'shop.tasks.charge',
            rows: [
                ['Job', 'shop.tasks.charge'],
                ['Job ID', 'b2'],
            ],
        });
    });

    it('lists the scheduled task as a command', () => {
        const context = eventContext(
            detail({
                contexts: {
                    schedule: {
                        command: 'reports:send',
                        description: 'Send the reports',
                        expression: '0 * * * *',
                    },
                },
                laravel: {
                    kind: 'command',
                    route: null,
                    queue_job: null,
                    command: {
                        name: 'reports:send',
                        scheduled: true,
                        expression: '0 * * * *',
                    },
                    versions: { laravel: '13.17.0', php: null, sdk: null },
                },
            }),
        );

        expect(context.task).toEqual({
            title: 'Command',
            name: 'reports:send',
            rows: [
                ['Command', 'reports:send'],
                ['Scheduled', 'Yes'],
                ['Schedule', '0 * * * *'],
                ['Description', 'Send the reports'],
            ],
        });
        expect(context.runtime).toBe('Laravel 13.17.0');
    });

    it('keeps each unknown context with its own name and keys', () => {
        const context = eventContext(
            detail({
                contexts: {
                    billing: { plan_name: 'pro' },
                    trace: { trace_id: '4b', op: 'http.server' },
                    empty: {},
                },
            }),
        );

        expect(context.parts).toEqual([
            {
                name: 'billing',
                title: 'billing',
                rows: [['plan_name', 'pro']],
                known: false,
            },
            {
                name: 'trace',
                title: 'Trace',
                rows: [
                    ['Trace ID', '4b'],
                    ['Operation', 'http.server'],
                ],
                known: true,
            },
        ]);
    });

    it('keeps a context of the app with the name job or command', () => {
        const context = eventContext(
            detail({
                contexts: {
                    job: { handler: 'ImportHandler', trigger: 'cron' },
                    command: { verb: 'MOVE' },
                },
            }),
        );

        expect(context.task).toBeNull();
        expect(context.parts).toEqual([
            {
                name: 'job',
                title: 'job',
                rows: [
                    ['handler', 'ImportHandler'],
                    ['trigger', 'cron'],
                ],
                known: false,
            },
            {
                name: 'command',
                title: 'command',
                rows: [['verb', 'MOVE']],
                known: false,
            },
        ]);
    });

    it('gives no name to a job with only a queue', () => {
        const context = eventContext(
            detail({ contexts: { job: { queue: 'emails', attempts: 2 } } }),
        );

        expect(context.task).toEqual({
            title: 'Job',
            name: null,
            rows: [
                ['Queue', 'emails'],
                ['Attempt', 2],
            ],
        });
        expect(context.parts).toEqual([]);
    });

    it('keeps a value that is equal to another fact', () => {
        const context = eventContext(
            detail({
                contexts: {
                    job: { name: 'sync', attempts: 3, timeout: 3 },
                    browser: { name: 'Chrome', version: '3' },
                },
            }),
        );

        expect(context.task?.rows).toContainEqual(['timeout', 3]);
        expect(context.parts[0].rows).toEqual([
            ['Name', 'Chrome'],
            ['Version', '3'],
        ]);
    });

    it('does not hide a value that no block shows', () => {
        const context = eventContext(
            detail({
                contexts: {
                    framework: {
                        name: 'laravel',
                        version: '12.0.0',
                        action: 'OtherController@show',
                    },
                    runtime: { version: '8.4' },
                },
                laravel: {
                    kind: 'route',
                    route: { action: 'CheckoutController@store' },
                    queue_job: null,
                    command: null,
                    versions: { laravel: '13.17.0', php: null, sdk: null },
                },
            }),
        );

        expect(context.runtime).toBe('Laravel 12.0.0');
        expect(context.facts).toEqual([
            ['Runtime version', '8.4'],
            ['Action', 'OtherController@show'],
        ]);
    });
});
