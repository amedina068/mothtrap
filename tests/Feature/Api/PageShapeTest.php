<?php

namespace Tests\Feature\Api;

use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\ListEventsTool;
use App\Mcp\Tools\ListIssuesTool;
use App\Mcp\Tools\ListProjectsTool;
use App\Mcp\Tools\ListReleasesTool;
use App\Models\Event;
use App\Models\Issue;
use App\Models\Project;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Laravel\Mcp\Server\Testing\TestResponse;
use Laravel\Sanctum\Sanctum;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * Every list of the web pages, the REST API and the MCP tools has the same
 * `meta` keys. The v0.1 keys (`current_page`, `last_page` and the page URLs)
 * are gone.
 */
class PageShapeTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const KEYS = ['from', 'next_cursor', 'per_page', 'prev_cursor', 'to', 'total'];

    private User $user;

    private Project $project;

    private Issue $issue;

    protected function setUp(): void
    {
        parent::setUp();
        [$this->user, $this->project] = $this->workspace();
        $this->issue = Issue::factory()->for($this->project)->create();
        Event::factory()->for($this->issue)->create();
        $this->project->releases()->create(['version' => '1.0.0']);
    }

    /**
     * Adds a second row to each list.
     */
    private function addSecondRows(): void
    {
        Project::factory()->create(['organization_id' => $this->project->organization_id, 'name' => 'Billing']);
        Issue::factory()->for($this->project)->create(['last_seen' => now()->subHour()]);
        Event::factory()->for($this->issue)->create();
        $this->project->releases()->create(['version' => '1.1.0']);
    }

    /**
     * @param  array<string, mixed>  $meta
     */
    private function assertPageMeta(array $meta): void
    {
        $keys = array_keys($meta);
        sort($keys);

        $this->assertSame(self::KEYS, $keys);
        $this->assertArrayNotHasKey('current_page', $meta);
    }

    private function url(string $path): string
    {
        return str_replace(['{project}', '{issue}'], [(string) $this->project->id, (string) $this->issue->id], $path);
    }

    /**
     * @return array<string, array{0: string}>
     */
    public static function apiLists(): array
    {
        return [
            'projects' => ['/api/v1/projects'],
            'issues' => ['/api/v1/projects/{project}/issues'],
            'events' => ['/api/v1/issues/{issue}/events'],
            'releases' => ['/api/v1/projects/{project}/releases'],
        ];
    }

    #[DataProvider('apiLists')]
    public function test_each_api_list_has_the_page_meta(string $path): void
    {
        Sanctum::actingAs($this->user, ['*']);

        $response = $this->getJson($this->url($path))->assertOk();

        $this->assertCount(1, $response->json('data'));
        $this->assertPageMeta($response->json('meta'));
        $response->assertJsonPath('meta.per_page', 25)
            ->assertJsonPath('meta.total', null)
            ->assertJsonPath('meta.next_cursor', null)
            ->assertJsonPath('meta.prev_cursor', null);
    }

    #[DataProvider('apiLists')]
    public function test_a_bad_or_tampered_cursor_gets_422(string $path): void
    {
        $this->addSecondRows();
        Sanctum::actingAs($this->user, ['*']);

        $cursor = $this->getJson($this->url($path).'?per_page=1')->json('meta.next_cursor');
        $this->assertIsString($cursor);

        $this->getJson($this->url($path).'?per_page=1&cursor='.$cursor)->assertOk()->assertJsonCount(1, 'data');
        $this->getJson($this->url($path).'?cursor=not-a-cursor')->assertUnprocessable()->assertJsonValidationErrors('cursor');
        $this->getJson($this->url($path).'?cursor=x'.$cursor)->assertUnprocessable()->assertJsonValidationErrors('cursor');
    }

    public function test_a_cursor_of_another_sort_gets_422(): void
    {
        $this->addSecondRows();
        Sanctum::actingAs($this->user, ['issues:read']);

        $cursor = $this->getJson("/api/v1/projects/{$this->project->id}/issues?per_page=1&sort=events")->json('meta.next_cursor');

        $this->getJson("/api/v1/projects/{$this->project->id}/issues?sort=first_seen&cursor={$cursor}")
            ->assertUnprocessable()
            ->assertJsonValidationErrors('cursor');
    }

    public function test_the_api_walks_to_the_last_page_and_back(): void
    {
        $this->addSecondRows();
        Sanctum::actingAs($this->user, ['issues:read']);
        $path = "/api/v1/projects/{$this->project->id}/issues?per_page=1";

        $first = $this->getJson($path)->assertJsonPath('meta.prev_cursor', null);
        $last = $this->getJson($path.'&cursor='.$first->json('meta.next_cursor'))->assertJsonCount(1, 'data');

        $last->assertJsonPath('meta.next_cursor', null);
        $this->assertIsString($last->json('meta.prev_cursor'));
        $this->getJson($path.'&cursor='.$last->json('meta.prev_cursor'))->assertJsonPath('data.0.id', $first->json('data.0.id'));
    }

    public function test_per_page_over_the_maximum_gets_the_maximum(): void
    {
        Sanctum::actingAs($this->user, ['issues:read']);

        $this->getJson("/api/v1/projects/{$this->project->id}/issues?per_page=1000")->assertOk()->assertJsonPath('meta.per_page', 100);
        $this->assertSame(100, $this->mcp(ListIssuesTool::class, ['project' => (string) $this->project->id, 'per_page' => 1000])['meta']['per_page']);
    }

    public function test_the_web_issue_list_uses_the_page_number_as_the_cursor(): void
    {
        Issue::factory()->for($this->project)->count(50)->create();
        $this->actingAs($this->user);

        $this->get("/projects/{$this->project->id}/issues")->assertInertia(fn (Assert $page) => $page
            ->has('issues.data', 50)
            ->where('issues.meta', ['per_page' => 50, 'total' => null, 'next_cursor' => '2', 'prev_cursor' => null, 'from' => 1, 'to' => 50])
            ->loadDeferredProps('total', fn (Assert $reload) => $reload->where('issues_total', 51)));

        $this->get("/projects/{$this->project->id}/issues?page=2")->assertInertia(fn (Assert $page) => $page
            ->has('issues.data', 1)
            ->where('issues.meta', ['per_page' => 50, 'total' => null, 'next_cursor' => null, 'prev_cursor' => '1', 'from' => 51, 'to' => 51]));

        // A page past the end is empty, not an error. It links to the page before it.
        $this->get("/projects/{$this->project->id}/issues?page=9")->assertOk()->assertInertia(fn (Assert $page) => $page
            ->has('issues.data', 0)
            ->where('issues.meta.next_cursor', null)
            ->where('issues.meta.prev_cursor', '8')
            ->where('issues.meta.from', null));
    }

    public function test_an_empty_web_list_has_total_zero_and_no_cursors(): void
    {
        $this->issue->events()->delete();
        $this->issue->delete();
        $this->actingAs($this->user);

        $this->get("/projects/{$this->project->id}/issues")->assertInertia(fn (Assert $page) => $page
            ->has('issues.data', 0)
            ->where('issues.meta', ['per_page' => 50, 'total' => null, 'next_cursor' => null, 'prev_cursor' => null, 'from' => null, 'to' => null])
            ->loadDeferredProps('total', fn (Assert $reload) => $reload->where('issues_total', 0)));
    }

    public function test_the_web_release_list_has_the_page_meta(): void
    {
        $this->actingAs($this->user);

        $this->get("/projects/{$this->project->id}/releases")->assertInertia(fn (Assert $page) => $page
            ->has('releases.data', 1)
            ->where('releases.meta', ['per_page' => 25, 'total' => 1, 'next_cursor' => null, 'prev_cursor' => null, 'from' => 1, 'to' => 1]));
    }

    /**
     * @param  class-string  $tool
     * @param  array<string, mixed>  $arguments
     */
    private function callTool(string $tool, array $arguments = []): TestResponse
    {
        return RustybarServer::actingAs($this->user)->tool($tool, $arguments);
    }

    /**
     * @param  class-string  $tool
     * @param  array<string, mixed>  $arguments
     * @return array<string, mixed>
     */
    private function mcp(string $tool, array $arguments = []): array
    {
        $raw = (fn () => $this->response->toArray())->call($this->callTool($tool, $arguments));

        return json_decode($raw['result']['content'][0]['text'], true);
    }

    /**
     * @return array<string, array{0: class-string, 1: array<string, string>}>
     */
    public static function mcpLists(): array
    {
        return [
            'list-projects' => [ListProjectsTool::class, []],
            'list-issues' => [ListIssuesTool::class, ['project' => '{project}']],
            'list-events' => [ListEventsTool::class, ['issue_id' => '{issue}']],
            'list-releases' => [ListReleasesTool::class, ['project' => '{project}']],
        ];
    }

    /**
     * @param  array<string, string>  $arguments
     * @return array<string, string>
     */
    private function arguments(array $arguments): array
    {
        return array_map(fn (string $value): string => $this->url($value), $arguments);
    }

    /**
     * @param  class-string  $tool
     * @param  array<string, string>  $arguments
     */
    #[DataProvider('mcpLists')]
    public function test_each_mcp_list_has_the_page_meta(string $tool, array $arguments): void
    {
        $page = $this->mcp($tool, $this->arguments($arguments));

        $this->assertCount(1, $page['data']);
        $this->assertPageMeta($page['meta']);
        $this->assertSame(25, $page['meta']['per_page']);
        $this->assertNull($page['meta']['next_cursor']);
    }

    /**
     * @param  class-string  $tool
     * @param  array<string, string>  $arguments
     */
    #[DataProvider('mcpLists')]
    public function test_an_mcp_list_pages_with_the_cursor(string $tool, array $arguments): void
    {
        $this->addSecondRows();
        $arguments = $this->arguments($arguments);

        $first = $this->mcp($tool, $arguments + ['per_page' => 1]);
        $this->assertIsString($first['meta']['next_cursor']);

        $second = $this->mcp($tool, $arguments + ['per_page' => 1, 'cursor' => $first['meta']['next_cursor']]);
        $this->assertCount(1, $second['data']);
        $this->assertNotSame($first['data'][0], $second['data'][0]);
        $this->assertNull($second['meta']['next_cursor']);

        $this->callTool($tool, $arguments + ['cursor' => 'x'.$first['meta']['next_cursor']])->assertSee('invalid_arguments');
    }

    public function test_the_mcp_event_list_uses_a_keyset_cursor_and_not_the_page_number(): void
    {
        Event::factory()->for($this->issue)->create();

        $first = $this->mcp(ListEventsTool::class, ['issue_id' => $this->issue->id, 'per_page' => 1]);

        $this->assertFalse(ctype_digit($first['meta']['next_cursor']));
        $this->assertNull($first['meta']['from']);
        $this->callTool(ListEventsTool::class, ['issue_id' => $this->issue->id, 'per_page' => 1, 'cursor' => '2'])->assertSee('invalid_arguments');
    }
}
