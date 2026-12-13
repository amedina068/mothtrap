<?php

namespace Database\Factories;

use App\Enums\Level;
use App\Models\Event;
use App\Models\Issue;
use Illuminate\Database\Eloquent\Factories\Factory;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;
use RuntimeException;

/**
 * Writes a normalized event from tests/fixtures/events into the payload.
 * By default the payload is the php-laravel-queue-job fixture with the
 * event_id of the row. As the Rust ingest does, it also writes the
 * (issue, environment) and (issue, release) pairs of the event.
 *
 * @extends Factory<Event>
 */
class EventFactory extends Factory
{
    public const DEFAULT_FIXTURE = 'php-laravel-queue-job';

    /**
     * @return array<string, mixed>
     */
    public static function loadFixture(string $name): array
    {
        $path = base_path("tests/fixtures/events/{$name}.json");

        if (! is_file($path)) {
            throw new RuntimeException("The event fixture {$name} does not exist.");
        }

        return json_decode((string) file_get_contents($path), true, flags: JSON_THROW_ON_ERROR);
    }

    /**
     * @return array<string, mixed>
     */
    public function definition(): array
    {
        return [
            'issue_id' => Issue::factory(),
            'project_id' => fn (array $attributes) => Issue::query()->whereKey($attributes['issue_id'])->value('project_id'),
            'event_id' => fn () => (string) Str::uuid(),
            'received_at' => now(),
            'occurred_at' => now(),
            'environment' => 'production',
            'release' => '2026.12.1',
            'level' => Level::Error,
            'platform' => 'php',
            'user_id' => null,
            'payload' => fn (array $attributes) => array_replace(
                self::loadFixture(self::DEFAULT_FIXTURE),
                ['event_id' => $attributes['event_id']],
            ),
        ];
    }

    public function configure(): static
    {
        return $this->afterCreating(function (Event $event): void {
            foreach (['issue_environments' => 'environment', 'issue_releases' => 'release'] as $table => $column) {
                if ($event->{$column} !== null) {
                    DB::table($table)->insertOrIgnore(['project_id' => $event->project_id, 'issue_id' => $event->issue_id, $column => $event->{$column}]);
                }
            }
        });
    }

    /**
     * Uses one fixture as the payload, and copies its fields into the
     * searchable columns, as the Rust ingest does.
     */
    public function fixture(string $name): static
    {
        $event = self::loadFixture($name);

        return $this->state(fn () => [
            'event_id' => $event['event_id'],
            'received_at' => Carbon::parse($event['received_at']),
            'occurred_at' => Carbon::parse($event['timestamp']),
            'environment' => $event['environment'] ?? null,
            'release' => $event['release'] ?? null,
            'level' => Level::from($event['level']),
            'platform' => $event['platform'],
            'user_id' => $event['user']['id'] ?? null,
            'payload' => $event,
        ]);
    }
}
