<?php

namespace App\Http\Controllers\Api\V1\Concerns;

use Illuminate\Contracts\Pagination\CursorPaginator;
use Illuminate\Http\Request;

/**
 * The paging helpers of the REST API. AuthorizesProjects has the
 * view-or-404 check.
 */
trait ApiHelpers
{
    public const MAX_PER_PAGE = 100;

    protected function perPage(Request $request): int
    {
        return max(1, min(self::MAX_PER_PAGE, (int) $request->query('per_page', 25)));
    }

    /**
     * @param  CursorPaginator<int, mixed>  $paginator
     * @return array{next_cursor: string|null, per_page: int}
     */
    protected function cursorMeta(CursorPaginator $paginator): array
    {
        return [
            'next_cursor' => $paginator->nextCursor()?->encode(),
            'per_page' => $paginator->perPage(),
        ];
    }
}
