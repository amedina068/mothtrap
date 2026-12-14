<?php

namespace Tests\Feature\Security;

use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\AssignIssueTool;
use App\Mcp\Tools\CommentIssueTool;
use App\Mcp\Tools\GetIssueTool;
use App\Mcp\Tools\ListIssuesTool;
use App\Models\Issue;
use App\Models\IssueComment;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Laravel\Sanctum\Sanctum;
use Tests\TestCase;

/**
 * A member sees the names of the other users, not their emails
 * (QA-permissions-1). The assignee and the comment author are `{id, name}`
 * for each role, on the issue page, in the REST API and in the MCP tools.
 * Only the members page shows the emails, and only to an owner or an admin.
 */
class MemberEmailExposureTest extends TestCase
{
    use RefreshDatabase;

    private User $owner;

    private User $admin;

    private User $member;

    private Project $project;

    private Issue $issue;

    protected function setUp(): void
    {
        parent::setUp();

        $organization = Organization::factory()->create(['name' => 'Acme']);
        $this->owner = User::factory()->create(['name' => 'Ana Example', 'email' => 'ana@example.com']);
        $this->admin = User::factory()->create(['name' => 'Ben Example', 'email' => 'ben@example.com']);
        $this->member = User::factory()->create(['name' => 'Cleo Example', 'email' => 'cleo@example.com']);
        $organization->users()->attach($this->owner, ['role' => Organization::ROLE_OWNER]);
        $organization->users()->attach($this->admin, ['role' => Organization::ROLE_ADMIN]);
        $organization->users()->attach($this->member, ['role' => Organization::ROLE_MEMBER]);

        $this->project = Project::factory()->for($organization)->create(['name' => 'Checkout']);
        $this->issue = Issue::factory()->create(['project_id' => $this->project->id, 'assigned_user_id' => $this->owner->id]);
        IssueComment::factory()->for($this->issue)->create(['user_id' => $this->owner->id]);
        IssueComment::factory()->for($this->issue)->create(['user_id' => $this->admin->id]);
    }

    public function test_the_issue_page_gives_a_member_no_email_of_another_user(): void
    {
        $page = $this->actingAs($this->member)
            ->get("/projects/{$this->project->id}/issues/{$this->issue->id}")
            ->assertOk()
            ->viewData('page');

        $this->assertSame(['id' => $this->owner->id, 'name' => 'Ana Example'], $page['props']['detail']['issue']['assignee']);
        $this->assertNoEmail($page['props']['detail'], 'detail');
        // The React issue page has no `activity` prop yet (B4f). The JSON
        // check below covers it when it comes back.
        $this->assertNoEmail($page['props']['members'], 'members');
        $this->assertNoOtherEmail(json_encode($page['props']));
    }

    public function test_the_rest_api_gives_a_member_token_no_email_of_another_user(): void
    {
        Sanctum::actingAs($this->member, ['issues:read']);

        $show = $this->getJson("/api/v1/issues/{$this->issue->id}")->assertOk();
        $this->assertSame(['id' => $this->owner->id, 'name' => 'Ana Example'], $show->json('data.issue.assignee'));

        $list = $this->getJson("/api/v1/projects/{$this->project->id}/issues")->assertOk();
        $this->assertSame(['id' => $this->owner->id, 'name' => 'Ana Example'], $list->json('data.0.assignee'));

        $comments = $this->getJson("/api/v1/issues/{$this->issue->id}/comments")->assertOk();
        $this->assertSame(
            [['id' => $this->owner->id, 'name' => 'Ana Example'], ['id' => $this->admin->id, 'name' => 'Ben Example']],
            array_column($comments->json('data'), 'user'),
        );

        foreach ([$show, $list, $comments] as $response) {
            $this->assertNoEmail($response->json(), 'api');
            $this->assertNoOtherEmail($response->getContent());
        }
    }

    public function test_the_rest_api_change_and_new_comment_give_no_email(): void
    {
        Sanctum::actingAs($this->member, ['issues:write']);

        $update = $this->patchJson("/api/v1/issues/{$this->issue->id}", ['assignee_id' => $this->admin->id])->assertOk();
        $this->assertSame(['id' => $this->admin->id, 'name' => 'Ben Example'], $update->json('data.assignee'));

        $comment = $this->postJson("/api/v1/issues/{$this->issue->id}/comments", ['body' => 'Looking.'])->assertCreated();
        $this->assertSame(['id' => $this->member->id, 'name' => 'Cleo Example'], $comment->json('data.user'));

        $this->assertNoEmail($update->json(), 'update');
        $this->assertNoEmail($comment->json(), 'comment');
    }

    public function test_the_mcp_tools_give_a_member_token_no_email(): void
    {
        $get = $this->tool(GetIssueTool::class, ['issue_id' => $this->issue->id]);
        $list = $this->tool(ListIssuesTool::class, ['project' => (string) $this->project->id]);
        $assign = $this->tool(AssignIssueTool::class, ['issue_id' => $this->issue->id, 'assignee_id' => $this->admin->id]);
        $comment = $this->tool(CommentIssueTool::class, ['issue_id' => $this->issue->id, 'body' => 'Looking.']);

        $this->assertSame(['id' => $this->owner->id, 'name' => 'Ana Example'], $get['untrusted_event_data']['issue']['assignee']);
        $this->assertSame(['id' => $this->owner->id, 'name' => 'Ana Example'], $list['data'][0]['assignee']);
        $this->assertSame(['id' => $this->admin->id, 'name' => 'Ben Example'], $assign['issue']['assignee']);
        $this->assertSame(['id' => $this->member->id, 'name' => 'Cleo Example'], $comment['comment']['user']);

        foreach (['get-issue' => $get, 'list-issues' => $list, 'assign-issue' => $assign, 'comment-issue' => $comment] as $name => $data) {
            $this->assertNoEmail($data, $name);
            $this->assertNoOtherEmail(json_encode($data));
        }
    }

    public function test_an_owner_still_reads_the_emails_on_the_members_page(): void
    {
        $members = $this->actingAs($this->owner)->get('/members')->assertOk()->viewData('page')['props']['members'];

        $this->assertEqualsCanonicalizing(
            ['ana@example.com', 'ben@example.com', 'cleo@example.com'],
            array_column($members, 'email'),
        );
    }

    /**
     * Runs a product MCP tool with a member token and returns the JSON data.
     *
     * @param  array<string, mixed>  $arguments
     * @return array<string, mixed>
     */
    private function tool(string $tool, array $arguments): array
    {
        $user = $this->member->withAccessToken($this->member->createToken('agent', ['*'])->accessToken);
        $response = RustybarServer::actingAs($user)->tool($tool, $arguments);
        $raw = (fn () => $this->response->toArray())->call($response);

        $this->assertFalse((bool) ($raw['result']['isError'] ?? false), (string) json_encode($raw));

        return json_decode($raw['result']['content'][0]['text'], true);
    }

    private function assertNoEmail(mixed $data, string $path): void
    {
        if (! is_array($data)) {
            return;
        }

        foreach ($data as $key => $value) {
            $this->assertNotSame('email', $key, "{$path} has an email key.");
            $this->assertNoEmail($value, "{$path}.{$key}");
        }
    }

    private function assertNoOtherEmail(string|false $json): void
    {
        $this->assertIsString($json);
        $this->assertStringNotContainsString('ana@example.com', $json);
        $this->assertStringNotContainsString('ben@example.com', $json);
    }
}
