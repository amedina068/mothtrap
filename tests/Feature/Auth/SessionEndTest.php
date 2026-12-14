<?php

namespace Tests\Feature\Auth;

use App\Models\Issue;
use App\Models\Organization;
use App\Models\Project;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * When the session ends, the next action of the page goes to the login page.
 * The login page then tells the user that the session ended. A plain visit
 * of a page by a guest shows no such notice.
 */
class SessionEndTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const NOTICE = 'Your session ended. Log in again.';

    private Project $project;

    private Issue $issue;

    protected function setUp(): void
    {
        parent::setUp();

        [, $this->project] = $this->workspace(Organization::ROLE_MEMBER);
        $this->issue = Issue::factory()->for($this->project)->create();
    }

    /**
     * @return array<string, string>
     */
    private function inertiaHeaders(): array
    {
        return ['X-Inertia' => 'true', 'X-Requested-With' => 'XMLHttpRequest'];
    }

    public function test_a_comment_after_the_session_ended_shows_the_notice_on_the_login_page(): void
    {
        $this->withHeaders($this->inertiaHeaders())
            ->post("/projects/{$this->project->id}/issues/{$this->issue->id}/comments", ['body' => 'Fixed in the next release.'])
            ->assertRedirect(route('login'))
            ->assertSessionHas('status', self::NOTICE);

        $this->flushHeaders()->get(route('login'))
            ->assertInertia(fn (Assert $page) => $page->component('auth/Login')->where('status', self::NOTICE));
    }

    public function test_a_bulk_resolve_after_the_session_ended_shows_the_notice(): void
    {
        $this->withHeaders($this->inertiaHeaders())
            ->post("/projects/{$this->project->id}/issues/bulk", ['ids' => [$this->issue->id], 'status' => 'resolved'])
            ->assertRedirect(route('login'))
            ->assertSessionHas('status', self::NOTICE);
    }

    public function test_a_post_after_the_session_ended_returns_to_the_page_after_login(): void
    {
        $issuePage = url("/projects/{$this->project->id}/issues/{$this->issue->id}");

        $this->withHeaders($this->inertiaHeaders())
            ->from($issuePage)
            ->post("/projects/{$this->project->id}/issues/{$this->issue->id}/comments", ['body' => 'Fixed in the next release.'])
            ->assertRedirect(route('login'));

        // Not the POST-only URL of the comment, which answers 405 to a GET.
        $this->assertSame($issuePage, session('url.intended'));
    }

    public function test_an_inertia_visit_after_the_session_ended_shows_the_notice_and_returns_to_the_page(): void
    {
        $url = "/projects/{$this->project->id}/issues";

        $this->withHeaders($this->inertiaHeaders())
            ->get($url)
            ->assertRedirect(route('login'))
            ->assertSessionHas('status', self::NOTICE);

        $this->assertSame(url($url), session('url.intended'));
    }

    public function test_a_plain_visit_by_a_guest_shows_no_notice(): void
    {
        $this->get('/projects')
            ->assertRedirect(route('login'))
            ->assertSessionMissing('status');

        $this->get(route('login'))
            ->assertInertia(fn (Assert $page) => $page->component('auth/Login')->where('status', null));
    }

    public function test_a_json_request_after_the_session_ended_gets_401(): void
    {
        $this->postJson("/projects/{$this->project->id}/issues/bulk", ['ids' => [$this->issue->id], 'status' => 'resolved'])
            ->assertUnauthorized();
    }
}
