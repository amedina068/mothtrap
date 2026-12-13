<?php

namespace Tests\Feature\Issues;

use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\ListIssuesTool;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Project;
use App\Models\User;
use App\Queries\IssueSearch;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;
use Inertia\Testing\AssertableInertia as Assert;
use Laravel\Mcp\Server\Testing\TestResponse;
use Laravel\Sanctum\Sanctum;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * The `tag` filter finds the issues with an event that has the tag
 * `key:value`. The web list, the REST API and MCP read the same filter.
 */
class IssueTagSearchTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private User $user;

    private Project $project;

    protected function setUp(): void
    {
        parent::setUp();

        [$this->user, $this->project] = $this->workspace();
    }

    /**
     * An issue with one event, and the tags of that event.
     *
     * @param  array<string, string>  $tags
     * @param  array<string, mixed>  $attributes
     */
    private function issueWithTags(string $title, array $tags, array $attributes = []): Issue
    {
        $issue = Issue::factory()->for($this->project)->create(['title' => $title] + $attributes);
        $event = Event::factory()->for($issue)->create(['project_id' => $this->project->id]);

        foreach ($tags as $key => $value) {
            DB::table('event_tags')->insert(['event_id' => $event->id, 'project_id' => $this->project->id, 'issue_id' => $issue->id, 'key' => $key, 'value' => $value]);
        }

        return $issue;
    }

    /**
     * @param  array<string, mixed>  $filters
     * @return list<string>
     */
    private function titles(array $filters): array
    {
        return IssueSearch::make($this->project, $filters)->pluck('title')->all();
    }

    public function test_the_web_list_shows_only_the_issues_with_the_tag(): void
    {
        $this->issueWithTags('Chrome crash', ['browser' => 'Chrome', 'os' => 'Linux']);
        $this->issueWithTags('Firefox crash', ['browser' => 'Firefox']);
        Issue::factory()->for($this->project)->create(['title' => 'No tags']);

        $this->actingAs($this->user)->get("/projects/{$this->project->id}/issues?tag[]=browser:Chrome")
            ->assertInertia(fn (Assert $page) => $page
                ->where('filters.tag', ['browser:Chrome'])
                ->has('issues.data', 1)
                ->where('issues.data.0.title', 'Chrome crash'));
    }

    public function test_the_filter_is_an_exact_match_of_the_key_and_the_value(): void
    {
        $this->issueWithTags('Chrome', ['browser' => 'Chrome']);
        $this->issueWithTags('Chrome Mobile', ['browser' => 'Chrome Mobile']);
        $this->issueWithTags('Lower case', ['browser' => 'chrome']);
        $this->issueWithTags('Other key', ['client' => 'Chrome']);

        $this->assertSame(['Chrome'], $this->titles(['tag' => ['browser:Chrome']]));
        $this->assertSame([], $this->titles(['tag' => ['browser:Chrom']]));
    }

    public function test_a_single_string_is_one_tag_filter(): void
    {
        $this->issueWithTags('Chrome', ['browser' => 'Chrome']);
        $this->issueWithTags('Firefox', ['browser' => 'Firefox']);

        $this->assertSame(['Chrome'], $this->titles(['tag' => 'browser:Chrome']));

        $this->actingAs($this->user)->get("/projects/{$this->project->id}/issues?tag=browser:Chrome")
            ->assertInertia(fn (Assert $page) => $page
                ->where('filters.tag', ['browser:Chrome'])
                ->where('issues.data.0.title', 'Chrome')
                ->has('issues.data', 1));
    }

    public function test_the_value_is_the_text_after_the_first_colon(): void
    {
        $this->issueWithTags('Example', ['url' => 'http://example.com']);
        $this->issueWithTags('Port', ['url' => 'http://example.com:8080/a:b']);

        $this->assertSame(['Example'], $this->titles(['tag' => ['url:http://example.com']]));
        $this->assertSame(['Port'], $this->titles(['tag' => ['url:http://example.com:8080/a:b']]));
        // The key ends at the first colon, so a key with a colon cannot match.
        $this->assertSame([], $this->titles(['tag' => ['url:http:example.com']]));
    }

    public function test_percent_and_underscore_in_a_value_match_as_text(): void
    {
        $this->issueWithTags('Percent', ['load' => '100%']);
        $this->issueWithTags('Underscore', ['job' => 'send_mail']);
        $this->issueWithTags('Other', ['load' => '1000', 'job' => 'sendxmail']);

        $this->assertSame(['Percent'], $this->titles(['tag' => ['load:100%']]));
        $this->assertSame([], $this->titles(['tag' => ['load:%']]));
        $this->assertSame(['Underscore'], $this->titles(['tag' => ['job:send_mail']]));
        $this->assertSame([], $this->titles(['tag' => ['job:send_ma%']]));
    }

    public function test_more_than_one_tag_filter_must_all_match(): void
    {
        $this->issueWithTags('Both', ['browser' => 'Chrome', 'os' => 'Linux']);
        $this->issueWithTags('Browser only', ['browser' => 'Chrome', 'os' => 'Windows']);

        $this->assertSame(['Both'], $this->titles(['tag' => ['browser:Chrome', 'os:Linux']]));
    }

    public function test_the_tags_can_come_from_different_events_of_the_issue(): void
    {
        $issue = $this->issueWithTags('Two events', ['browser' => 'Chrome']);
        $second = Event::factory()->for($issue)->create(['project_id' => $this->project->id]);
        DB::table('event_tags')->insert(['event_id' => $second->id, 'project_id' => $this->project->id, 'issue_id' => $issue->id, 'key' => 'os', 'value' => 'Linux']);

        $this->assertSame(['Two events'], $this->titles(['tag' => ['browser:Chrome', 'os:Linux']]));
    }

    public function test_the_tag_filter_works_with_the_environment_release_status_and_text_filters(): void
    {
        $match = $this->issueWithTags('Checkout match', ['browser' => 'Chrome']);
        DB::table('issue_environments')->insert(['project_id' => $this->project->id, 'issue_id' => $match->id, 'environment' => 'staging']);
        DB::table('issue_releases')->insert(['project_id' => $this->project->id, 'issue_id' => $match->id, 'release' => '1.0.0']);
        // Event::factory() writes the pairs production and 2026.12.1.
        $this->issueWithTags('Checkout production', ['browser' => 'Chrome']);
        $this->issueWithTags('Checkout resolved', ['browser' => 'Chrome'], ['status' => 'resolved']);

        $this->assertSame(['Checkout match'], $this->titles(['tag' => ['browser:Chrome'], 'environment' => 'staging', 'release' => '1.0.0', 'query' => 'checkout']));
        $this->assertSame(['Checkout resolved'], $this->titles(['tag' => ['browser:Chrome'], 'status' => 'resolved']));
    }

    public function test_the_tags_of_another_project_do_not_match(): void
    {
        $other = Issue::factory()->create(['title' => 'Other project']);
        $event = Event::factory()->for($other)->create(['project_id' => $other->project_id]);
        DB::table('event_tags')->insert(['event_id' => $event->id, 'project_id' => $other->project_id, 'issue_id' => $other->id, 'key' => 'browser', 'value' => 'Chrome']);

        $this->assertSame([], $this->titles(['tag' => ['browser:Chrome']]));
    }

    public function test_the_key_and_the_value_are_trimmed_and_a_repeated_tag_is_one_filter(): void
    {
        $this->issueWithTags('Chrome', ['browser' => 'Chrome']);

        $this->assertSame(['Chrome'], $this->titles(['tag' => [' browser : Chrome ']]));
        $this->assertSame(['Chrome'], $this->titles(['tag' => ['browser:Chrome', 'browser:Chrome']]));
    }

    public function test_an_empty_tag_is_no_filter(): void
    {
        $this->issueWithTags('Chrome', ['browser' => 'Chrome']);

        $this->assertSame(['Chrome'], $this->titles(['tag' => '']));
        $this->assertSame(['Chrome'], $this->titles(['tag' => ['', '  ', null]]));
        $this->assertSame(['Chrome'], $this->titles(['tag' => []]));
    }

    public function test_the_longest_key_and_value_are_valid(): void
    {
        $key = str_repeat('k', 64);
        $value = str_repeat('v', 200);
        $this->issueWithTags('Long', [$key => $value]);

        $this->assertSame(['Long'], $this->titles(['tag' => ["{$key}:{$value}"]]));
    }

    public function test_three_tag_filters_are_valid(): void
    {
        $this->issueWithTags('Three', ['a' => '1', 'b' => '2', 'c' => '3']);

        $this->assertSame(['Three'], $this->titles(['tag' => ['a:1', 'b:2', 'c:3']]));
    }

    /**
     * @return array<string, array{0: mixed}>
     */
    public static function badTags(): array
    {
        return [
            'four filters' => [['a:1', 'b:2', 'c:3', 'd:4']],
            'no colon' => [['browser']],
            'empty key' => [[':Chrome']],
            'empty value' => [['browser:']],
            'blank value' => [['browser:   ']],
            'key of 65 characters' => [[str_repeat('k', 65).':v']],
            'value of 201 characters' => [['k:'.str_repeat('v', 201)]],
            'not a string' => [[['browser:Chrome']]],
            'a number' => [123],
        ];
    }

    #[DataProvider('badTags')]
    public function test_a_bad_tag_filter_is_a_validation_error(mixed $tag): void
    {
        $this->expectException(ValidationException::class);

        IssueSearch::make($this->project, ['tag' => $tag]);
    }

    public function test_the_api_filters_by_tag_and_refuses_a_fourth_tag(): void
    {
        $this->issueWithTags('Chrome', ['browser' => 'Chrome']);
        $this->issueWithTags('Firefox', ['browser' => 'Firefox']);
        Sanctum::actingAs($this->user, ['issues:read']);
        $url = "/api/v1/projects/{$this->project->id}/issues";

        $this->getJson("{$url}?tag[]=browser:Chrome")->assertOk()
            ->assertJsonCount(1, 'data')->assertJsonPath('data.0.title', 'Chrome');
        $this->getJson("{$url}?tag=browser:Firefox")->assertOk()
            ->assertJsonCount(1, 'data')->assertJsonPath('data.0.title', 'Firefox');
        $this->getJson("{$url}?tag[]=a:1&tag[]=b:2&tag[]=c:3&tag[]=d:4")->assertUnprocessable()->assertJsonValidationErrors('tag');
        $this->getJson("{$url}?tag[]=browser")->assertUnprocessable()->assertJsonValidationErrors('tag.0');
        $this->getJson("{$url}?tag[]=k:".str_repeat('v', 201))->assertUnprocessable()->assertJsonValidationErrors('tag.0');
    }

    public function test_mcp_filters_by_tag_and_refuses_a_fourth_tag(): void
    {
        $this->issueWithTags('Chrome crash', ['browser' => 'Chrome']);
        $this->issueWithTags('Firefox crash', ['browser' => 'Firefox']);

        $this->callTool(['tag' => ['browser:Chrome']])->assertOk()->assertSee('Chrome crash')->assertDontSee('Firefox crash');
        $this->callTool(['tag' => 'browser:Firefox'])->assertOk()->assertSee('Firefox crash')->assertDontSee('Chrome crash');
        $this->callTool(['tag' => ['a:1', 'b:2', 'c:3', 'd:4']])->assertSee('invalid_arguments');
        $this->callTool(['tag' => [':Chrome']])->assertSee('invalid_arguments');
    }

    public function test_a_bad_tag_in_the_web_url_shows_the_default_list(): void
    {
        $this->actingAs($this->user)->get("/projects/{$this->project->id}/issues?tag[]=a:1&tag[]=b:2&tag[]=c:3&tag[]=d:4")
            ->assertRedirect("/projects/{$this->project->id}/issues");
    }

    public function test_the_web_list_with_a_tag_runs_no_count_and_pages_with_simple_paginate(): void
    {
        foreach (range(1, 52) as $n) {
            $this->issueWithTags("Chrome {$n}", ['browser' => 'Chrome'], ['last_seen' => now()->subMinutes($n)]);
        }

        $this->issueWithTags('Firefox', ['browser' => 'Firefox']);
        $queries = [];
        DB::listen(function (QueryExecuted $query) use (&$queries): void {
            $queries[] = $query->sql;
        });

        $this->actingAs($this->user)->get("/projects/{$this->project->id}/issues?tag[]=browser:Chrome")
            ->assertInertia(fn (Assert $page) => $page
                ->has('issues.data', 50)
                ->where('issues.meta.total', null)
                ->where('issues.meta.next_cursor', '2'));

        $this->assertSame([], array_values(array_filter($queries, fn (string $sql): bool => str_contains(strtolower($sql), 'count('))));

        $this->actingAs($this->user)->get("/projects/{$this->project->id}/issues?tag[]=browser:Chrome&page=2")
            ->assertInertia(fn (Assert $page) => $page
                ->has('issues.data', 2)
                ->where('issues.data.0.title', 'Chrome 51')
                ->where('issues.data.1.title', 'Chrome 52')
                ->where('issues.meta.next_cursor', null));
    }

    public function test_each_tag_filter_set_has_its_own_total(): void
    {
        $this->issueWithTags('Chrome', ['browser' => 'Chrome']);
        $this->issueWithTags('Firefox one', ['browser' => 'Firefox']);
        $this->issueWithTags('Firefox two', ['browser' => 'Firefox']);
        $url = "/projects/{$this->project->id}/issues";

        $this->assertSame(1, $this->total("{$url}?tag[]=browser:Chrome"));
        $this->assertSame(2, $this->total("{$url}?tag[]=browser:Firefox"));
        $this->assertSame(3, $this->total($url));
    }

    private function total(string $url): int
    {
        $total = null;

        $this->actingAs($this->user)->get($url)->assertInertia(function (Assert $page) use (&$total): void {
            $page->loadDeferredProps('total', function (Assert $reload) use (&$total): void {
                $total = $reload->toArray()['props']['issues_total'];
            });
        });

        return $total;
    }

    /**
     * @param  array<string, mixed>  $arguments
     */
    private function callTool(array $arguments): TestResponse
    {
        $token = $this->user->createToken('agent', ['*'])->accessToken;

        return RustybarServer::actingAs($this->user->withAccessToken($token))
            ->tool(ListIssuesTool::class, $arguments + ['project' => (string) $this->project->id]);
    }
}
