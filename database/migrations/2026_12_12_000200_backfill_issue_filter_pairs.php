<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Query\Builder;
use Illuminate\Database\Query\JoinClause;
use Illuminate\Support\Facades\DB;

/**
 * Writes the (issue, environment) and (issue, release) pairs of the events
 * that the ingest stored before the pair tables existed. New events get
 * their pairs from the Rust ingest.
 *
 * The migration reads the issues in chunks of 200 ids. For each chunk it
 * reads the distinct values of the events through the index
 * (issue_id, received_at). The releases also come from issues.first_release
 * and issues.last_release, because the retention job can delete the events
 * of that release. The values are the column values as they are: the
 * events columns have the same length as the pair columns.
 *
 * Each chunk is one short write, outside a migration transaction. A failed
 * run can start again from the beginning: ON CONFLICT DO NOTHING skips the
 * pairs that are already there. While this migration runs, the ingest waits,
 * because EXPECTED_MIGRATION in ingest/crates/ingest-db/src/schema.rs names
 * this file. The spool keeps the new events.
 */
return new class extends Migration
{
    public $withinTransaction = false;

    /**
     * The number of issues in one chunk.
     */
    private const CHUNK = 200;

    /**
     * The number of rows in one insert on SQLite. Three bindings for each row
     * stay below the SQLite limit of 32766 bindings.
     */
    private const SQLITE_ROWS = 500;

    public function up(): void
    {
        $pgsql = DB::getDriverName() === 'pgsql';

        // Each chunk is a commit. On Postgres, the commits of this session
        // do not wait for the disk, so the run takes about half the time. A
        // crash loses only the last chunks. The WAL keeps the order, so the
        // migrations row is never kept without the chunks before it, and the
        // next migrate runs the backfill again.
        if ($pgsql) {
            DB::statement('SET synchronous_commit = off');
        }

        try {
            $after = 0;

            while (($ids = DB::table('issues')->where('id', '>', $after)->orderBy('id')->limit(self::CHUNK)->pluck('id'))->isNotEmpty()) {
                $first = (int) $ids->first();
                $after = (int) $ids->last();

                $this->copy('issue_environments', 'environment', $this->eventValues('environment', $first, $after));
                $this->copy('issue_releases', 'release', $this->issueReleases($first, $after)->union($this->eventValues('release', $first, $after)));
            }
        } finally {
            if ($pgsql) {
                DB::statement('RESET synchronous_commit');
            }
        }
    }

    /**
     * The pairs stay. The migration 2026_12_12_000100 drops the tables.
     */
    public function down(): void {}

    /**
     * The distinct (project_id, issue_id, value) rows of the events of the
     * issues from $first to $last.
     */
    private function eventValues(string $column, int $first, int $last): Builder
    {
        return DB::table('issues')
            ->join('events', function (JoinClause $join) use ($column): void {
                $join->on('events.issue_id', '=', 'issues.id')->whereNotNull("events.{$column}");
            })
            ->whereBetween('issues.id', [$first, $last])
            ->distinct()
            ->select(['issues.project_id', 'issues.id as issue_id', "events.{$column} as value"]);
    }

    /**
     * The first and the last release of the issues from $first to $last.
     */
    private function issueReleases(int $first, int $last): Builder
    {
        $release = fn (string $column): Builder => DB::table('issues')
            ->whereBetween('id', [$first, $last])
            ->whereNotNull($column)
            ->select(['project_id', 'id as issue_id', "{$column} as value"]);

        return $release('first_release')->union($release('last_release'));
    }

    private function copy(string $table, string $column, Builder $values): void
    {
        $columns = ['project_id', 'issue_id', $column];

        if (DB::getDriverName() !== 'sqlite') {
            DB::table($table)->insertOrIgnoreUsing($columns, $values);

            return;
        }

        // On SQLite, the read holds no write lock. The write is a short
        // transaction, so the long read of a noisy issue does not stop the
        // other writers.
        $rows = array_map(fn (object $row): array => [
            'project_id' => $row->project_id,
            'issue_id' => $row->issue_id,
            $column => $row->value,
        ], $values->get()->all());

        DB::transaction(function () use ($table, $rows): void {
            foreach (array_chunk($rows, self::SQLITE_ROWS) as $chunk) {
                DB::table($table)->insertOrIgnore($chunk);
            }
        });
    }
};
