<?php

use App\Jobs\RecordQueueHeartbeat;
use App\Support\Instance\Heartbeats;
use Illuminate\Foundation\Inspiring;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schedule;

Artisan::command('inspire', function () {
    $this->comment(Inspiring::quote());
})->purpose('Display an inspiring quote');

// The rustybar jobs. The s6 service rustybar-scheduler runs schedule:work.
Schedule::command('rustybar:prune')->dailyAt('03:15')->withoutOverlapping()->onOneServer();
Schedule::command('rustybar:issues:unmute')->everyMinute()->withoutOverlapping();

/*
| The database cache store removes an expired row only when a request reads
| the same key again. The issue list caches a total for each search, so this
| job removes the expired rows every hour.
*/
Schedule::call(fn () => DB::connection(config('cache.stores.database.connection'))
    ->table(config('cache.stores.database.table'))
    ->where('expiration', '<=', now()->getTimestamp())
    ->delete())
    ->name('rustybar:cache-prune')
    ->hourly()
    ->when(fn (): bool => config('cache.default') === 'database');

/*
| The heartbeats of rustybar:status and rustybar:doctor. The scheduler writes
| its own beat, and a queue worker writes the queue beat.
*/
Schedule::call(fn () => Heartbeats::beat(Heartbeats::SCHEDULER))
    ->name('rustybar:scheduler-heartbeat')
    ->everyMinute();

Schedule::job(new RecordQueueHeartbeat)
    ->name(RecordQueueHeartbeat::class)
    ->everyMinute();
