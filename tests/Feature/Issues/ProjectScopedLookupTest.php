<?php

namespace Tests\Feature\Issues;

use App\Enums\IssueStatus;
use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\AssignIssueTool;
use App\Mcp\Tools\CommentIssueTool;
use App\Mcp\Tools\GetIssueTool;
use App\Mcp\Tools\ListEventsTool;
use App\Mcp\Tools\MuteIssueTool;
use App\Mcp\Tools\ResolveIssueTool;
use App\Mcp\Tools\UnresolveIssueTool;
use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Laravel\Sanctum\Sanctum;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * An issue or a project that the user cannot see answers the same 404 as a
 * record that does not exist, on the web, the REST API and the MCP tools. An
 * issue of project B in a URL of project A is not found either. The answer
 * must not show that the record exists, and nothing is written.
 */
class ProjectScopedLookupTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private User $user;

    private Project $project;

    private Organization $organization;

    protected function setUp(): void
    {
        parent::setUp();

        // The production body has no trace, so two bodies can be compared.
        config(['app.debug' => false]);
        [$this->user, $this->project, $this->organization] = $this->workspace(Organization::ROLE_MEMBER);
    }

    /**
     * @return array<string, array{0: string, 1: string, 2?: array<string, mixed>}>
     */
    public static function apiIssueRequests(): array
    {
        return [
            'get the issue' => ['GET', ''],
            'list the events' => ['GET', '/events'],
            'list the comments' => ['GET', '/comments'],
            'add a comment' => ['POST', '/comments', ['body' => 'A note']],
            'change the state with valid input' => ['PATCH', '', ['status' => 'resolved']],
            'change the state with invalid input' => ['PATCH', '', ['status' => 'not-a-status', 'muted_until' => 'next week']],
            'change the assignee' => ['PATCH', '', ['assignee_id' => null]],
        ];
    }

    /**
     * @param  array<string, mixed>  $input
     */
    #[DataProvider('apiIssueRequests')]
    public function test_the_api_answers_a_hidden_issue_like_a_missing_issue(string $method, string $path, array $input = []): void
    {
        Sanctum::actingAs($this->user, ['*']);
        $hidden = Issue::factory()->create(['assigned_user_id' => User::factory()->create()->id]);
        $before = $this->state($hidden);

        $hiddenBody = $this->json($method, "/api/v1/issues/{$hidden->id}{$path}", $input)->assertNotFound()->getContent();

        $this->assertSame($before, $this->state($hidden));
        $this->assertSame(0, $hidden->activity()->count());
        $this->assertSame(0, $hidden->comments()->count());

        $hidden->delete();
        $missingBody = $this->json($method, "/api/v1/issues/{$hidden->id}{$path}", $input)->assertNotFound()->getContent();

        $this->assertSame($missingBody, $hiddenBody);
    }

    /**
     * @return array<string, array{0: string}>
     */
    public static function apiProjectPaths(): array
    {
        return [
            'get the project' => [''],
            'list the issues' => ['/issues'],
            'list the releases' => ['/releases'],
            'get an event' => ['/events/00000000-0000-4000-8000-000000000000'],
        ];
    }

    #[DataProvider('apiProjectPaths')]
    public function test_the_api_answers_a_hidden_project_like_a_missing_project(string $path): void
    {
        Sanctum::actingAs($this->user, ['*']);
        $hidden = Project::factory()->create();

        $hiddenBody = $this->getJson("/api/v1/projects/{$hidden->id}{$path}")->assertNotFound()->getContent();

        $hidden->delete();
        $missingBody = $this->getJson("/api/v1/projects/{$hidden->id}{$path}")->assertNotFound()->getContent();

        $this->assertSame($missingBody, $hiddenBody);
    }

    public function test_the_web_answers_a_hidden_project_like_a_missing_project(): void
    {
        $hidden = Issue::factory()->create();
        $url = "/projects/{$hidden->project_id}/issues/{$hidden->id}";

        $hiddenBody = $this->actingAs($this->user)->getJson($url)->assertNotFound()->getContent();

        $hidden->project->delete();

        $this->assertSame($this->getJson($url)->assertNotFound()->getContent(), $hiddenBody);
    }

    /**
     * @return array<string, array{0: string, 1: string, 2?: array<string, mixed>}>
     */
    public static function webIssueRequests(): array
    {
        return [
            'show the issue' => ['GET', ''],
            'change the status' => ['POST', '/status', ['status' => 'resolved']],
            'change the status with invalid input' => ['POST', '/status', ['status' => 'not-a-status']],
            'change the assignee' => ['POST', '/assignee', ['assignee_id' => null]],
            'add a comment' => ['POST', '/comments', ['body' => 'A note']],
        ];
    }

    /**
     * Project B is in the organization of the user, so the user can see it.
     * The URL names project A, so the issue is not found.
     *
     * @param  array<string, mixed>  $input
     */
    #[DataProvider('webIssueRequests')]
    public function test_the_web_has_no_issue_of_project_b_under_project_a(string $method, string $path, array $input = []): void
    {
        $other = Issue::factory()->for(Project::factory()->for($this->organization))->create([
            'assigned_user_id' => $this->memberOf($this->organization)->id,
        ]);
        $before = $this->state($other);

        $this->actingAs($this->user)
            ->call($method, "/projects/{$this->project->id}/issues/{$other->id}{$path}", $input)
            ->assertNotFound();

        $this->assertSame($before, $this->state($other));
        $this->assertSame(0, $other->activity()->count());
        $this->assertSame(0, $other->comments()->count());
    }

    /**
     * @return array<string, array{0: class-string, 1: array<string, mixed>}>
     */
    public static function mcpTools(): array
    {
        return [
            'get-issue' => [GetIssueTool::class, []],
            'list-events' => [ListEventsTool::class, []],
            'comment-issue' => [CommentIssueTool::class, ['body' => 'A note']],
            'resolve-issue' => [ResolveIssueTool::class, ['in_release' => '2026.12.1']],
            'unresolve-issue' => [UnresolveIssueTool::class, []],
            'mute-issue' => [MuteIssueTool::class, ['for_hours' => 6]],
            'assign-issue' => [AssignIssueTool::class, ['assignee_email' => null]],
        ];
    }

    /**
     * @param  class-string  $tool
     * @param  array<string, mixed>  $arguments
     */
    #[DataProvider('mcpTools')]
    public function test_mcp_answers_a_hidden_issue_like_a_missing_issue(string $tool, array $arguments): void
    {
        $hidden = Issue::factory()->create([
            'status' => IssueStatus::Resolved,
            'assigned_user_id' => User::factory()->create()->id,
        ]);
        $before = $this->state($hidden);

        $hiddenError = $this->mcpError($tool, ['issue_id' => $hidden->id] + $arguments);

        $this->assertSame($before, $this->state($hidden));
        $this->assertSame(0, $hidden->activity()->count());
        $this->assertSame(0, $hidden->comments()->count());

        $hidden->delete();

        $this->assertSame($this->mcpError($tool, ['issue_id' => $hidden->id] + $arguments), $hiddenError);
        $this->assertStringContainsString('issue_not_found', $hiddenError);
    }

    /**
     * @param  class-string  $tool
     * @param  array<string, mixed>  $arguments
     */
    private function mcpError(string $tool, array $arguments): string
    {
        $user = $this->user->withAccessToken($this->user->createToken('agent', ['*'])->accessToken);
        $response = RustybarServer::actingAs($user)->tool($tool, $arguments);
        $raw = (fn () => $this->response->toArray())->call($response);

        $this->assertTrue($raw['result']['isError'] ?? false, 'The MCP tool did not return an error.');

        return $raw['result']['content'][0]['text'];
    }

    /**
     * @return array<string, mixed>
     */
    private function state(Issue $issue): array
    {
        return $issue->fresh()->only(['status', 'resolved_at', 'resolved_in_release', 'muted_until', 'assigned_user_id', 'is_regression']);
    }
}
