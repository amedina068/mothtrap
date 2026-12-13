<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

/**
 * The pair tables of the issue filters. Each row is one distinct
 * (issue, environment) or (issue, release) pair. The Rust ingest writes the
 * rows in the transaction of the event. docs/schema.md describes the tables.
 *
 * The primary key starts with issue_id, so it also serves the cascade delete
 * of an issue. The index (project_id, value, issue_id) serves the filter
 * from the index only. project_id has no foreign key, as in event_tags.
 *
 * EXPECTED_MIGRATION in ingest/crates/ingest-db/src/schema.rs names this
 * file, so the ingest waits until this migration ran.
 */
return new class extends Migration
{
    public function up(): void
    {
        // The foreign keys lock the issues table for a short time. On
        // Postgres, the migration fails after 5 seconds and does not stop
        // the ingest behind a long transaction. Run it again to retry.
        if (DB::getDriverName() === 'pgsql') {
            DB::statement("SET LOCAL lock_timeout = '5s'");
        }

        Schema::create('issue_environments', function (Blueprint $table) {
            $table->unsignedBigInteger('project_id');
            $table->foreignId('issue_id')->constrained()->cascadeOnDelete();
            $table->string('environment', 64);

            $table->primary(['issue_id', 'environment']);
            $table->index(['project_id', 'environment', 'issue_id']);
        });

        Schema::create('issue_releases', function (Blueprint $table) {
            $table->unsignedBigInteger('project_id');
            $table->foreignId('issue_id')->constrained()->cascadeOnDelete();
            $table->string('release', 200);

            $table->primary(['issue_id', 'release']);
            $table->index(['project_id', 'release', 'issue_id']);
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('issue_releases');
        Schema::dropIfExists('issue_environments');
    }
};
