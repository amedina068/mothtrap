<?php

namespace Tests\Feature\Security;

use App\Models\Issue;
use App\Models\NotificationChannel;
use App\Models\OrganizationInvitation;
use App\Models\Project;
use App\Models\User;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Testing\TestResponse;
use Laravel\Sanctum\Sanctum;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * A record of another organization and a record that does not exist give
 * the same 404 answer. The JSON body never names an internal class, so an
 * outsider cannot scan ids to learn which records exist (QA-permissions-2).
 */
class NotFoundBodyTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const BODY = ['message' => 'We cannot find this page.'];

    public function test_the_web_routes_give_one_json_404_body(): void
    {
        [$outsider] = $this->workspace();
        [, $project, $organization] = $this->workspace();
        $channel = NotificationChannel::factory()->for($organization)->create();
        $member = $this->memberOf($organization);
        $invitation = OrganizationInvitation::factory()->for($organization)->create();
        $issue = Issue::factory()->for($project)->create();

        $this->actingAs($outsider);

        $pairs = [
            ['PATCH', "/channels/{$channel->id}", '/channels/'.$this->missingId(NotificationChannel::class), ['name' => 'X']],
            ['DELETE', "/members/{$member->id}", '/members/'.$this->missingId(User::class), []],
            ['DELETE', "/members/invitations/{$invitation->id}", '/members/invitations/'.$this->missingId(OrganizationInvitation::class), []],
            ['POST', "/projects/{$project->id}/issues/{$issue->id}/status", '/projects/'.$this->missingId(Project::class)."/issues/{$issue->id}/status", ['status' => 'resolved']],
            ['POST', "/projects/{$project->id}/issues/{$issue->id}/status", "/projects/{$project->id}/issues/".$this->missingId(Issue::class).'/status', ['status' => 'resolved']],
        ];

        foreach ($pairs as [$method, $otherOrganization, $missing, $data]) {
            $this->assertOneNotFoundBody($this->json($method, $otherOrganization, $data), "{$method} {$otherOrganization}");
            $this->assertOneNotFoundBody($this->json($method, $missing, $data), "{$method} {$missing}");
        }
    }

    public function test_the_api_gives_one_json_404_body(): void
    {
        [$outsider] = $this->workspace();
        [, $project] = $this->workspace();
        $issue = Issue::factory()->for($project)->create();
        Sanctum::actingAs($outsider, ['*']);

        foreach ([
            "/api/v1/projects/{$project->id}",
            '/api/v1/projects/'.$this->missingId(Project::class),
            "/api/v1/issues/{$issue->id}",
            '/api/v1/issues/'.$this->missingId(Issue::class),
        ] as $uri) {
            $this->assertOneNotFoundBody($this->getJson($uri), $uri);
        }
    }

    public function test_the_html_404_page_stays_the_same(): void
    {
        config(['app.debug' => false]);
        [$outsider] = $this->workspace();
        [, $project] = $this->workspace();

        foreach (["/projects/{$project->id}/issues", '/projects/'.$this->missingId(Project::class).'/issues'] as $uri) {
            $this->actingAs($outsider)->get($uri)
                ->assertNotFound()
                ->assertSee('We cannot find this page')
                ->assertDontSee('App\\Models', false);
        }
    }

    private function assertOneNotFoundBody(TestResponse $response, string $request): void
    {
        $this->assertSame(404, $response->status(), $request);
        $this->assertSame(self::BODY, $response->json(), $request);
        $this->assertStringNotContainsString('App\\\\Models', (string) $response->getContent(), $request);
    }

    /**
     * An id above every real row of the model, so it cannot exist.
     *
     * @param  class-string<Model>  $model
     */
    private function missingId(string $model): int
    {
        return (int) $model::query()->max('id') + 1;
    }
}
