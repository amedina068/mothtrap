import { describe, expect, it } from 'vitest';

import {
    issueClass,
    issueMessage,
    issueOrigin,
    shortCulprit,
    shortOrigin,
} from '@/lib/issue-title';

describe('issueMessage and issueClass', () => {
    it.each([
        [
            'Illuminate\\Database\\QueryException: SQLSTATE[40001]: Deadlock found',
            'SQLSTATE[40001]: Deadlock found',
            'Illuminate\\Database\\QueryException',
        ],
        ["KeyError: 'currency'", "'currency'", 'KeyError'],
        ['Error: Card declined', 'Card declined', 'Error'],
        [
            'shop.errors.ChargeError: No price',
            'No price',
            'shop.errors.ChargeError',
        ],
        [
            'TypeError: App\\Models\\Coupon::apply(): Argument #1 is null',
            'App\\Models\\Coupon::apply(): Argument #1 is null',
            'TypeError',
        ],
        ['UnhandledRejection: Status 502', 'Status 502', 'UnhandledRejection'],
        ['*url.Error: no such host', 'no such host', '*url.Error'],
    ])('splits %s', (title, message, type) => {
        expect(issueMessage(title)).toBe(message);
        expect(issueClass(title)).toBe(type);
    });

    it.each([
        'Retrying charge 4 of 5 for order 1042',
        'Deprecated: strftime() is deprecated',
        'Low disk space on worker-2: 512 MB free',
        'Vue warn: Invalid prop: type check failed for prop "amount"',
        'cache.miss: key 7',
        '<b>not bold</b>',
        '',
    ])('keeps the message event %s as it is', (title) => {
        expect(issueMessage(title)).toBe(title);
        expect(issueClass(title)).toBeNull();
    });

    it.each([
        ['App\\Exceptions\\EmptyCart', 'EmptyCart'],
        ['App\\Exceptions\\EmptyCart: ', 'EmptyCart'],
        ['ValueError', 'ValueError'],
    ])('shows the short class of %s when it has no message', (title, name) => {
        expect(issueMessage(title)).toBe(name);
        expect(issueClass(title)).toBe(title.replace(': ', ''));
    });
});

describe('a title with no message', () => {
    it.each([
        ['shop.errors.ChargeError', 'ChargeError'],
        ['java.lang.IllegalStateException', 'IllegalStateException'],
        ['App\\Exceptions\\EmptyCart', 'EmptyCart'],
        ['Billing::Declined', 'Declined'],
    ])('shortens the class %s', (title, name) => {
        expect(issueMessage(title)).toBe(name);
    });

    it.each([
        'payment.Failed',
        'api.example.com/v1/Orders',
        'storage/logs/Laravel.Log',
        'UnhandledRejection',
        'Checkout.Step.Two',
    ])('does not cut the message %s', (title) => {
        expect(issueMessage(title)).toBe(title);
        expect(issueClass(title)).toBeNull();
        expect(issueOrigin({ title, culprit: null })).toBeNull();
    });
});

describe('an event with no exception', () => {
    it.each([
        'PaymentError: retry in 5 seconds',
        'App\\Exceptions\\EmptyCart',
        'queue.WorkerError',
    ])('keeps the title %s', (title) => {
        expect(issueMessage(title, false)).toBe(title);
        expect(issueOrigin({ title, culprit: 'health.disk' }, false)).toBe(
            'health.disk',
        );
    });
});

describe('shortOrigin', () => {
    const short = (type: string, culprit: string | null, columns = 23) =>
        shortOrigin({ title: `${type}: No stock`, culprit }, columns);

    it('keeps a text that fits in two rows', () => {
        expect(short('PaymentDeclined', 'CheckoutController::pay')).toBe(
            'PaymentDeclined · CheckoutController::pay',
        );
        // The names break before a capital letter: "RateLimitException · /
        // StripeGateway::refund".
        expect(short('RateLimitException', 'StripeGateway::refund')).toBe(
            'RateLimitException · StripeGateway::refund',
        );
    });

    it('cuts the class first, then the place, and never the function', () => {
        expect(
            short(
                'MaxAttemptsExceededException',
                'App\\Jobs\\SendInvoiceEmail',
            ),
        ).toMatch(/^MaxAttempts\w*… · SendInvoiceEmail$/);

        const place = 'App\\InventoryReservationService::reserveStockForOrder';
        const text = short('InventoryReservationException', place) ?? '';
        expect(text).toMatch(/^…\w*Service::reserveStockForOrder$/);
        expect(text.length).toBeLessThanOrEqual(46);

        expect(short('InventoryReservationException', place, 80)).toBe(
            'InventoryReservationException · InventoryReservationService::reserveStockForOrder',
        );
    });

    it('is fast for a very long name', () => {
        const long = 'aB'.repeat(500);
        const start = performance.now();

        for (let row = 0; row < 100; row++) {
            expect(short(`${long}Error`, `${long}::run`)).toMatch(/^….+::run$/);
        }

        expect(performance.now() - start).toBeLessThan(1000);
    });

    it('cuts a class with no place at its end', () => {
        expect(short(`${'Inventory'.repeat(8)}Exception`, null)).toMatch(
            /^Inventory\w+…$/,
        );
    });
});

describe('issueOrigin', () => {
    it('joins the short class and the short culprit', () => {
        expect(
            issueOrigin({
                title: 'Illuminate\\Database\\QueryException: Deadlock',
                culprit: 'App\\Jobs\\SyncInventory::handle',
            }),
        ).toBe('QueryException · SyncInventory::handle');
    });

    it('does not repeat the class that is line 1', () => {
        expect(
            issueOrigin({ title: 'App\\EmptyCart', culprit: 'App\\Cart::pay' }),
        ).toBe('Cart::pay');
        expect(
            issueOrigin({ title: 'App\\EmptyCart', culprit: null }),
        ).toBeNull();
    });

    it('shows the culprit only for a message', () => {
        expect(
            issueOrigin({ title: 'Disk is full', culprit: 'health.disk' }),
        ).toBe('health.disk');
    });
});

describe('shortCulprit', () => {
    it.each([
        ['App\\Jobs\\SyncInventory::handle', 'SyncInventory::handle'],
        ['App\\Jobs\\SendInvoiceEmail', 'SendInvoiceEmail'],
        ['GET /api/v2/carts', 'GET /api/v2/carts'],
        ['{closure:routes/web.php:13}', '{closure:routes/web.php:13}'],
        ['src/api/client.ts in request', 'src/api/client.ts in request'],
    ])('shortens %s', (culprit, short) => {
        expect(shortCulprit(culprit)).toBe(short);
    });
});
