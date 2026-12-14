<?php

namespace Tests\Feature\Issues;

use App\Models\Event;
use App\Models\EventTag;
use App\Models\Issue;
use App\Models\User;
use App\Support\IssueDetail;
use Database\Factories\EventFactory;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Tests\TestCase;

class IssueDetailTest extends TestCase
{
    use RefreshDatabase;

    public function test_the_laravel_queue_job_event(): void
    {
        $issue = Issue::factory()->create();
        $event = Event::factory()->for($issue)->fixture('php-laravel-queue-job')->create();

        $detail = IssueDetail::for($issue);

        $this->assertSame($event->event_id, $detail['event']['event_id']);
        $this->assertSame('2026-12-11T10:00:01Z', $detail['event']['received_at']);
        $this->assertSame('App\\Jobs\\SendInvoiceEmail', $detail['event']['transaction']);
        $this->assertCount(1, $detail['exceptions']);
        $this->assertSame('RuntimeException', $detail['exceptions'][0]['type']);

        // The frames are only under the exception. The most recent call is first.
        $this->assertArrayNotHasKey('frames', $detail);
        $frames = $detail['exceptions'][0]['frames'];
        $this->assertSame('App\\Services\\InvoiceMailer::send', $frames[0]['function']);
        $this->assertTrue($frames[0]['in_app']);
        $this->assertSame(27, $frames[0]['lineno']);
        $this->assertCount(3, $frames[0]['pre_context']);
        $this->assertFalse($frames[3]['in_app']);

        $this->assertSame('queue.job', $detail['breadcrumbs'][0]['category']);
        $this->assertSame(['id' => '42', 'email' => 'ana@example.com'], $detail['user']);
        $this->assertNull($detail['request']);
        $this->assertSame('Linux', $detail['contexts']['os']['name']);

        $this->assertSame('queue_job', $detail['laravel']['kind']);
        $this->assertSame([
            'job' => 'App\\Jobs\\SendInvoiceEmail',
            'queue' => 'emails',
            'connection' => 'redis',
            'attempts' => 3,
            'message_id' => '5d1c7b8e-2f4a-4e6b-9c3d-8a7f6e5d4c3b',
        ], $detail['laravel']['queue_job']);
        $this->assertSame('v13.17.0', $detail['laravel']['versions']['laravel']);
        $this->assertSame('8.4.28', $detail['laravel']['versions']['php']);
    }

    public function test_a_laravel_http_event_shows_the_route(): void
    {
        $issue = Issue::factory()->create();
        Event::factory()->for($issue)->fixture('pii-scrubbed')->create();

        $detail = IssueDetail::for($issue);

        $this->assertSame('route', $detail['laravel']['kind']);
        $this->assertSame(['method' => 'POST', 'uri' => 'POST /checkout/pay', 'url' => 'https://shop.example.com/checkout/pay'], $detail['laravel']['route']);
        $this->assertSame([['token', '[Filtered]'], ['page', '2']], $detail['request']['query']);
        $this->assertSame('[Filtered]', $detail['request']['headers']['Authorization']);
        $this->assertSame('[Filtered]', $detail['request']['data']['password']);
    }

    public function test_a_rollbar_php_artisan_command_shows_the_command(): void
    {
        $issue = Issue::factory()->create();
        Event::factory()->for($issue)->fixture('rollbar-message')->create();

        $laravel = IssueDetail::for($issue)['laravel'];

        $this->assertSame('command', $laravel['kind']);
        $this->assertSame(['name' => 'export:nightly', 'input' => 'export:nightly'], $laravel['command']);
    }

    public function test_the_chained_exception_is_newest_first(): void
    {
        $issue = Issue::factory()->create();
        Event::factory()->for($issue)->fixture('python-chained-exception')->create();

        $detail = IssueDetail::for($issue);

        $this->assertSame(['RefundError', 'KeyError'], array_column($detail['exceptions'], 'type'));
        $this->assertArrayNotHasKey('frames', $detail);
        $this->assertNotEmpty($detail['exceptions'][0]['frames']);
        $this->assertNull($detail['laravel']);
        $this->assertSame('POST', $detail['request']['method']);
    }

    public function test_a_message_event_has_no_exception(): void
    {
        $issue = Issue::factory()->create();
        Event::factory()->for($issue)->fixture('rollbar-message')->create();

        $detail = IssueDetail::for($issue);

        $this->assertSame([], $detail['exceptions']);
        $this->assertArrayNotHasKey('frames', $detail);
        $this->assertNotNull($detail['event']['message']);
    }

    public function test_the_stack_trace_of_a_message_is_one_entry_with_no_type(): void
    {
        $issue = Issue::factory()->create();
        $payload = EventFactory::loadFixture('message-only');
        $payload['stacktrace'] = ['frames' => [
            ['function' => 'main', 'filename' => 'billing/run.py', 'lineno' => 3, 'in_app' => true],
            ['function' => 'charge', 'filename' => 'billing/charge.py', 'lineno' => 41, 'in_app' => true],
        ]];
        Event::factory()->for($issue)->create(['payload' => $payload]);

        $detail = IssueDetail::for($issue);

        $this->assertArrayNotHasKey('frames', $detail);
        $this->assertCount(1, $detail['exceptions']);
        $this->assertNull($detail['exceptions'][0]['type']);
        $this->assertSame('Retrying charge 3 of 5 for order 1042', $detail['exceptions'][0]['value']);
        $this->assertSame(['charge', 'main'], array_column($detail['exceptions'][0]['frames'], 'function'));
    }

    public function test_the_issue_times_are_utc_with_a_z(): void
    {
        $issue = Issue::factory()->create([
            'first_seen' => '2026-12-11 08:00:00',
            'last_seen' => '2026-12-11 09:00:00',
            'regressed_at' => '2026-12-11 08:30:00',
            'resolved_at' => null,
        ]);

        $detail = IssueDetail::for($issue);

        $this->assertSame('2026-12-11T08:00:00Z', $detail['issue']['first_seen']);
        $this->assertSame('2026-12-11T09:00:00Z', $detail['issue']['last_seen']);
        $this->assertSame('2026-12-11T08:30:00Z', $detail['issue']['regressed_at']);
        $this->assertNull($detail['issue']['resolved_at']);
    }

    public function test_the_counts_are_the_count_fields_of_the_issue(): void
    {
        $issue = Issue::factory()->create(['times_seen' => 12, 'users_seen' => 4, 'last_seen' => '2026-12-13 10:00:00']);

        $counts = IssueDetail::counts($issue);

        $this->assertSame(['last_seen' => '2026-12-13T10:00:00Z', 'times_seen' => 12, 'users_seen' => 4], $counts);
        $this->assertSame($counts, array_intersect_key(IssueDetail::issue($issue), $counts));
    }

    public function test_an_issue_with_no_event(): void
    {
        $issue = Issue::factory()->create();

        $detail = IssueDetail::for($issue);

        $this->assertNull($detail['event']);
        $this->assertNull($detail['navigation']);
        $this->assertSame([], $detail['exceptions']);
        $this->assertSame($issue->title, $detail['issue']['title']);
    }

    public function test_the_navigation_and_a_selected_event(): void
    {
        $issue = Issue::factory()->create();
        [$first, $second, $third] = Event::factory()->for($issue)->count(3)->create();

        $latest = IssueDetail::for($issue);
        $this->assertSame($third->event_id, $latest['event']['event_id']);
        $this->assertSame(['older' => $second->event_id, 'newer' => null, 'oldest' => $first->event_id, 'latest' => $third->event_id], $latest['navigation']);

        $middle = IssueDetail::for($issue, $second);
        $this->assertSame($second->event_id, $middle['event']['event_id']);
        $this->assertSame($first->event_id, $middle['navigation']['older']);
        $this->assertSame($third->event_id, $middle['navigation']['newer']);
    }

    public function test_the_tag_summary_has_the_top_values_and_their_share(): void
    {
        $issue = Issue::factory()->create();
        $events = Event::factory()->for($issue)->count(4)->sequence(
            ['environment' => 'production', 'release' => '1.0'],
            ['environment' => 'production', 'release' => '1.1'],
            ['environment' => 'production', 'release' => '1.1'],
            ['environment' => 'staging', 'release' => '1.1'],
        )->create();

        foreach ($events as $index => $event) {
            EventTag::factory()->for($event)->create(['key' => 'browser', 'value' => $index === 0 ? 'Firefox' : 'Chrome']);
        }

        $tags = collect(IssueDetail::for($issue)['tags'])->keyBy('key');

        $this->assertSame(['browser', 'environment', 'release'], $tags->keys()->all());
        $this->assertSame(4, $tags['browser']['total']);
        $this->assertSame([
            ['value' => 'Chrome', 'count' => 3, 'share' => 0.75],
            ['value' => 'Firefox', 'count' => 1, 'share' => 0.25],
        ], $tags['browser']['values']);
        $this->assertSame([
            ['value' => 'production', 'count' => 3, 'share' => 0.75],
            ['value' => 'staging', 'count' => 1, 'share' => 0.25],
        ], $tags['environment']['values']);
        $this->assertSame('1.1', $tags['release']['values'][0]['value']);
    }

    public function test_the_assignee(): void
    {
        $user = User::factory()->create(['name' => 'Ana Example', 'email' => 'ana@example.com']);
        $issue = Issue::factory()->create(['assigned_user_id' => $user->id]);

        $this->assertSame(['id' => $user->id, 'name' => 'Ana Example', 'email' => 'ana@example.com'], IssueDetail::for($issue)['issue']['assignee']);
    }

    public function test_a_broken_payload_still_shows_the_issue(): void
    {
        $this->withoutExceptionHandling();
        $issue = Issue::factory()->create();
        $event = Event::factory()->for($issue)->create();
        DB::table('events')->where('id', $event->id)->update(['payload' => 'not gzip']);

        $detail = IssueDetail::for($issue);

        $this->assertSame($event->event_id, $detail['event']['event_id']);
        $this->assertSame([], $detail['exceptions']);
    }

    /**
     * Each fixture of the contract gives a result that encodes as JSON.
     */
    public function test_each_fixture_gives_a_json_result(): void
    {
        foreach (glob(base_path('tests/fixtures/events/*.json')) as $path) {
            $issue = Issue::factory()->create();
            Event::factory()->for($issue)->fixture(basename($path, '.json'))->create();

            $json = json_encode(IssueDetail::for($issue), JSON_THROW_ON_ERROR);

            $this->assertNotEmpty($json, basename($path));
        }
    }
}
