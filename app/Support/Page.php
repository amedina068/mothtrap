<?php

namespace App\Support;

use Illuminate\Contracts\Pagination\CursorPaginator;
use Illuminate\Contracts\Pagination\LengthAwarePaginator;
use Illuminate\Contracts\Pagination\Paginator;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Pagination\Cursor;
use Illuminate\Validation\ValidationException;
use UnexpectedValueException;

/**
 * The one page shape of every list: the web pages, the REST API and the MCP
 * tools. A page is `{data, meta}`. A key of `meta` with no value is null.
 *
 * A cursor is an opaque string. Send `next_cursor` or `prev_cursor` back to
 * get the next or the previous page. A keyset cursor has a signature, so a
 * changed cursor gets a 422. The cursor of an offset page is the page number
 * as a string.
 *
 * @phpstan-type PageMeta array{per_page: int, total: int|null, next_cursor: string|null, prev_cursor: string|null, from: int|null, to: int|null}
 */
final class Page
{
    /** The page size of the API and the MCP tools when the caller sends none. */
    public const PER_PAGE = 25;

    /** The largest page size of the API and the MCP tools. */
    public const MAX_PER_PAGE = 100;

    /**
     * The page size from `per_page`: from 1 to 100, 25 when it is not a number.
     */
    public static function perPage(mixed $value): int
    {
        return is_numeric($value) ? max(1, min(self::MAX_PER_PAGE, (int) $value)) : self::PER_PAGE;
    }

    /**
     * Runs a keyset query from a cursor that this class signed. A bad cursor
     * and a cursor of another sort get a validation error on `$param`.
     *
     * @template TModel of Model
     *
     * @param  Builder<TModel>  $query
     * @return CursorPaginator<int, TModel>
     */
    public static function cursorPaginate(Builder $query, int $perPage, mixed $cursor, string $param = 'cursor'): CursorPaginator
    {
        $decoded = self::decodeCursor($cursor, $param);

        try {
            // An empty string keeps Laravel from reading an unsigned cursor from the request.
            return $query->cursorPaginate($perPage, ['*'], $param, $decoded ?? '');
        } catch (UnexpectedValueException) {
            throw self::badCursor($param);
        }
    }

    /**
     * The page number from an offset cursor. No cursor is page 1.
     */
    public static function pageNumber(mixed $cursor, string $param = 'cursor'): int
    {
        if ($cursor === null || $cursor === '') {
            return 1;
        }

        if (! is_string($cursor) || ! ctype_digit($cursor) || (int) $cursor < 1) {
            throw self::badCursor($param);
        }

        return (int) $cursor;
    }

    /**
     * A page of a query with a total.
     *
     * @template T
     *
     * @param  LengthAwarePaginator<int, mixed>  $paginator
     * @param  array<int, T>  $data
     * @return array{data: array<int, T>, meta: PageMeta}
     */
    public static function fromOffset(LengthAwarePaginator $paginator, array $data): array
    {
        $page = $paginator->currentPage();

        return self::make($data, $paginator->perPage(), $paginator->total(),
            $paginator->hasMorePages() ? (string) ($page + 1) : null,
            $page > 1 ? (string) min($page - 1, max(1, $paginator->lastPage())) : null,
            $paginator->firstItem(), $paginator->lastItem());
    }

    /**
     * A page of a query with no total.
     *
     * @template T
     *
     * @param  Paginator<int, mixed>  $paginator
     * @param  array<int, T>  $data
     * @return array{data: array<int, T>, meta: PageMeta}
     */
    public static function fromSimple(Paginator $paginator, array $data): array
    {
        $page = $paginator->currentPage();

        return self::make($data, $paginator->perPage(), null,
            $paginator->hasMorePages() ? (string) ($page + 1) : null,
            $page > 1 ? (string) ($page - 1) : null,
            $paginator->firstItem(), $paginator->lastItem());
    }

    /**
     * A page of a keyset query. It has no total and no item numbers.
     *
     * @template T
     *
     * @param  CursorPaginator<int, mixed>  $paginator
     * @param  array<int, T>  $data
     * @return array{data: array<int, T>, meta: PageMeta}
     */
    public static function fromCursor(CursorPaginator $paginator, array $data): array
    {
        return self::make($data, $paginator->perPage(), null,
            self::encodeCursor($paginator->nextCursor()), self::encodeCursor($paginator->previousCursor()), null, null);
    }

    /**
     * @template T
     *
     * @param  array<int, T>  $data
     * @return array{data: array<int, T>, meta: PageMeta}
     */
    private static function make(array $data, int $perPage, ?int $total, ?string $next, ?string $previous, ?int $from, ?int $to): array
    {
        return [
            'data' => $data,
            'meta' => [
                'per_page' => $perPage,
                'total' => $total,
                'next_cursor' => $next,
                'prev_cursor' => $previous,
                'from' => $from,
                'to' => $to,
            ],
        ];
    }

    private static function encodeCursor(?Cursor $cursor): ?string
    {
        if ($cursor === null) {
            return null;
        }

        $encoded = $cursor->encode();

        return $encoded.'.'.self::signature($encoded);
    }

    private static function decodeCursor(mixed $value, string $param): ?Cursor
    {
        if ($value === null || $value === '') {
            return null;
        }

        $parts = is_string($value) ? explode('.', $value, 2) : [];
        $cursor = count($parts) === 2 && hash_equals(self::signature($parts[0]), $parts[1])
            ? Cursor::fromEncoded($parts[0])
            : null;

        return $cursor ?? throw self::badCursor($param);
    }

    private static function signature(string $encoded): string
    {
        return substr(hash_hmac('sha256', 'page-cursor|'.$encoded, (string) config('app.key')), 0, 32);
    }

    private static function badCursor(string $param): ValidationException
    {
        return ValidationException::withMessages([
            $param => 'The cursor is not valid. Send the next_cursor or prev_cursor value of the last page, with the same filters and sort.',
        ]);
    }
}
