<?php

namespace Tests\Feature\Issues;

use App\Actions\Issues\CommentOnIssue;
use App\Enums\IssueStatus;
use App\Models\Issue;
use App\Models\IssueComment;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use Illuminate\Auth\Access\AuthorizationException;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Validation\ValidationException;
use Tests\TestCase;

/**
 * The shared comment action. The dashboard, the REST API and the MCP tools
 * call it, so it checks the policy and writes one activity row.
 */
class IssueActionsTest extends TestCase
{
    use RefreshDatabase;

    private User $member;

    private Issue $issue;

    protected function setUp(): void
    {
        parent::setUp();

        $organization = Organization::factory()->create();
        $this->member = User::factory()->create();
        $organization->users()->attach($this->member, ['role' => Organization::ROLE_MEMBER]);
        $project = Project::factory()->for($organization)->create();
        $this->issue = Issue::factory()->for($project)->create(['last_release' => '2026.12.3']);
    }

    public function test_comment_creates_the_comment_and_the_activity(): void
    {
        $comment = app(CommentOnIssue::class)->handle($this->issue, $this->member, '  The customer has no email. Fix in the import.  ');

        $this->assertInstanceOf(IssueComment::class, $comment);
        $this->assertSame('The customer has no email. Fix in the import.', $comment->body);
        $this->assertSame($this->member->id, $comment->user_id);
        $this->assertSame(['comment_id' => $comment->id], $this->issue->activity()->sole()->data);
        $this->assertSame('commented', $this->issue->activity()->sole()->type);
    }

    public function test_comment_refuses_an_empty_body(): void
    {
        $this->expectException(ValidationException::class);

        app(CommentOnIssue::class)->handle($this->issue, $this->member, '   ');
    }

    public function test_comment_refuses_a_user_of_another_organization(): void
    {
        $stranger = User::factory()->create();

        try {
            app(CommentOnIssue::class)->handle($this->issue, $stranger, 'A note');
            $this->fail('The action accepted a user of another organization.');
        } catch (AuthorizationException) {
            $this->assertSame(0, $this->issue->activity()->count());
            $this->assertSame(0, $this->issue->comments()->count());
            $this->assertSame(IssueStatus::Unresolved, $this->issue->fresh()->status);
        }
    }
}
