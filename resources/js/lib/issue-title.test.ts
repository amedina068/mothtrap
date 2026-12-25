import { describe, expect, it } from 'vitest';

import {
    issueClass,
    issueMessage,
    issueOrigin,
    shortCulprit,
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
