<?php

namespace Tests\Feature\Instance;

use Illuminate\Console\Scheduling\Event;
use Illuminate\Console\Scheduling\Schedule;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Tests\TestCase;

/**
 * The database cache store removes an expired row only when the same key is
 * read again. An hourly job removes the other expired rows.
 */
class CachePruneScheduleTest extends TestCase
{
    use RefreshDatabase;

    public function test_the_hourly_job_removes_the_expired_cache_rows(): void
    {
        config(['cache.default' => 'database']);
        DB::table('cache')->insert([
            ['key' => 'expired', 'value' => 's:1:"a";', 'expiration' => now()->subSecond()->getTimestamp()],
            ['key' => 'fresh', 'value' => 's:1:"b";', 'expiration' => now()->addMinute()->getTimestamp()],
        ]);

        $job = $this->job();
        $this->assertSame('0 * * * *', $job->expression);
        $this->assertTrue($job->filtersPass($this->app));
        $job->run($this->app);

        $this->assertSame(['fresh'], DB::table('cache')->pluck('key')->all());
    }

    public function test_the_job_does_not_run_with_another_cache_store(): void
    {
        config(['cache.default' => 'array']);

        $this->assertFalse($this->job()->filtersPass($this->app));
    }

    private function job(): Event
    {
        $job = collect($this->app->make(Schedule::class)->events())
            ->first(fn (Event $event): bool => $event->description === 'rustybar:cache-prune');
        $this->assertNotNull($job, 'The schedule has no rustybar:cache-prune job.');

        return $job;
    }
}
