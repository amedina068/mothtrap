<?php

namespace Tests\Feature\Commands;

use App\Enums\IssueStatus;
use App\Enums\Level;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\User;
use App\Support\DemoData;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

class DemoCommandTest extends TestCase
{
    use RefreshDatabase;
    use RunsJsonCommands;

    public function test_it_seeds_a_demo_organization(): void
    {
        [$exitCode, $json] = $this->runJson('rustybar:demo', ['--password' => 'a-demo-password']);

        $this->assertSame(0, $exitCode);
        $this->assertSame('created', $json['data']['status']);
        $this->assertSame(2, $json['data']['projects']);
        $this->assertGreaterThanOrEqual(25, $json['data']['issues']);
        $this->assertStringContainsString('/login/link/', $json['data']['login_url']);

        $organization = Organization::query()->where('slug', DemoData::ORGANIZATION_SLUG)->sole();
        $issues = Issue::query()->whereIn('project_id', $organization->projects()->select('id'))->get();

        foreach (IssueStatus::cases() as $status) {
            $this->assertTrue($issues->contains('status', $status), "No {$status->value} issue.");
        }

        foreach (Level::cases() as $level) {
            $this->assertTrue($issues->contains('level', $level), "No {$level->value} issue.");
        }

        $this->assertTrue($issues->contains('is_regression', true));
        $this->assertGreaterThan(0, DB::table('issue_hourly_counts')->count());
        $this->assertGreaterThan(0, DB::table('event_tags')->count());

        // Each name and address uses example.com.
        foreach (User::query()->pluck('email') as $email) {
            $this->assertStringEndsWith('@example.com', $email);
        }

        // Each stored payload decodes, and its event id is the column value.
        Event::query()->each(fn (Event $event) => $this->assertSame($event->event_id, $event->payload['event_id']));

        $owner = User::query()->where('email', 'ana@example.com')->sole();
        $project = $organization->projects()->orderBy('id')->first();
        $issue = $project->issues()->orderBy('id')->first();

        $this->actingAs($owner)->get("/projects/{$project->id}/issues")->assertOk()
            ->assertInertia(fn (Assert $page) => $page->loadDeferredProps('total', fn (Assert $reload) => $reload
                ->where('issues_total', fn (int $total) => $total > 5)));
        $this->actingAs($owner)->get("/projects/{$project->id}/issues/{$issue->id}")->assertOk();
    }

    public function test_the_demo_issues_have_the_filter_pairs_of_their_events(): void
    {
        $this->runJson('rustybar:demo');

        foreach (['environment' => 'issue_environments', 'release' => 'issue_releases'] as $column => $table) {
            $missing = DB::table('events')
                ->whereNotExists(fn ($pairs) => $pairs->selectRaw('1')->from($table)
                    ->whereColumn("{$table}.issue_id", 'events.issue_id')
                    ->whereColumn("{$table}.project_id", 'events.project_id')
                    ->whereColumn("{$table}.{$column}", "events.{$column}"))
                ->count();

            $this->assertGreaterThan(0, DB::table($table)->count(), $table);
            $this->assertSame(0, $missing, "Events with no pair in {$table}.");
        }

        $this->assertSame(0, Issue::query()
            ->whereNotExists(fn ($pairs) => $pairs->selectRaw('1')->from('issue_releases')
                ->whereColumn('issue_releases.issue_id', 'issues.id')
                ->whereColumn('issue_releases.release', 'issues.last_release'))
            ->count(), 'Issues with no pair for the last release.');
    }

    public function test_a_second_run_is_a_conflict_and_fresh_seeds_again(): void
    {
        $this->runJson('rustybar:demo');

        [$exitCode, $json] = $this->runJson('rustybar:demo');
        $this->assertSame(3, $exitCode);
        $this->assertSame('demo_exists', $json['errors'][0]['code']);

        [$exitCode, $json] = $this->runJson('rustybar:demo', ['--fresh' => true]);
        $this->assertSame(0, $exitCode);
        $this->assertNull($json['data']['password'], 'The owner exists, so the command shows no password.');
        $this->assertSame(1, Organization::query()->where('slug', DemoData::ORGANIZATION_SLUG)->count());
    }
}
