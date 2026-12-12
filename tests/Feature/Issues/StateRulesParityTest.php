<?php

namespace Tests\Feature\Issues;

use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\AssignIssueTool;
use App\Mcp\Tools\MuteIssueTool;
use App\Mcp\Tools\ResolveIssueTool;
use App\Mcp\Tools\UnresolveIssueTool;
use App\Models\Issue;
use App\Models\IssueActivity;
use App\Models\Organization;
use App\Models\Project;
use App\Models\User;
use App\Support\TokenAbilities;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Carbon;
use Illuminate\Testing\TestResponse as HttpResponse;
use Laravel\Mcp\Server\Testing\TestResponse as McpResponse;
use Laravel\Sanctum\Sanctum;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * One data set goes to the three entry points that change the state of an
 * issue: the web endpoints, the REST API and the MCP tools. Each one must
 * give the same result: the same error fields and messages for invalid
 * input, and the same issue state for valid input.
 *
 * The MCP tool comes from the status: `resolved` calls resolve-issue,
 * `muted` calls mute-issue, `unresolved` calls unresolve-issue, and input
 * with no status calls assign-issue. The MCP error has the messages only,
 * so the test compares the messages.
 */
class StateRulesParityTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private User $user;

    private Project $project;

    private Organization $organization;

    protected function setUp(): void
    {
        parent::setUp();

        Carbon::setTestNow('2026-12-11 10:00:00');
        [$this->user, $this->project, $this->organization] = $this->workspace(Organization::ROLE_MEMBER);
    }

    /**
     * The input, the fields that get an error, and the attributes of the
     * issue. `in_release` with `in_next_release: false` is refused too,
     * because `prohibits` counts false as present. A client must send
     * `in_next_release` only when it is true.
     *
     * @return array<string, array{0: array<string, mixed>, 1: list<string>, 2?: array<string, mixed>}>
     */
    public static function invalidInput(): array
    {
        return [
            'a release and the next release' => [['status' => 'resolved', 'in_release' => '2026.12.1', 'in_next_release' => true], ['in_release', 'in_next_release']],
            'a release and the next release set to false' => [['status' => 'resolved', 'in_release' => '2026.12.1', 'in_next_release' => false], ['in_release', 'in_next_release']],
            'a release that is too long' => [['status' => 'resolved', 'in_release' => str_repeat('1', 201)], ['in_release']],
            'a next release that is not a boolean' => [['status' => 'resolved', 'in_next_release' => 'soon'], ['in_next_release']],
            'the next release of an issue with no release' => [['status' => 'resolved', 'in_next_release' => true], ['in_next_release'], ['last_release' => null]],
            'a mute end in the past' => [['status' => 'muted', 'muted_until' => '2001-01-01T00:00:00Z'], ['muted_until']],
            'a mute end that is not a date' => [['status' => 'muted', 'muted_until' => 'next week'], ['muted_until']],
            'an assignee that does not exist' => [['assignee_id' => 'missing'], ['assignee_id']],
            'an assignee of another organization' => [['assignee_id' => 'outsider'], ['assignee_id']],
        ];
    }

    /**
     * The input, the state of the issue after the change, and the
     * attributes of the issue before the change.
     *
     * @return array<string, array{0: array<string, mixed>, 1: array<string, mixed>, 2?: array<string, mixed>}>
     */
    public static function validInput(): array
    {
        return [
            'resolve in the next release' => [['status' => 'resolved', 'in_next_release' => true], ['status' => 'resolved', 'resolved_in_release' => '2026.12.3']],
            'resolve in a release' => [['status' => 'resolved', 'in_release' => '2026.12.1'], ['status' => 'resolved', 'resolved_in_release' => '2026.12.1']],
            'resolve with the next release set to false' => [['status' => 'resolved', 'in_next_release' => false], ['status' => 'resolved', 'resolved_in_release' => null]],
            'mute until a time' => [['status' => 'muted', 'muted_until' => '2099-01-01T00:00:00Z'], ['status' => 'muted', 'muted_until' => '2099-01-01 00:00:00']],
            'mute with no end' => [['status' => 'muted'], ['status' => 'muted', 'muted_until' => null]],
            'unresolve' => [['status' => 'unresolved'], ['status' => 'unresolved', 'resolved_in_release' => null], ['status' => 'resolved', 'resolved_in_release' => '2026.12.1']],
            'assign a member' => [['assignee_id' => 'member'], ['assigned_user_id' => 'member']],
            'remove the assignee' => [['assignee_id' => null], ['assigned_user_id' => null], ['assigned_user_id' => 'member']],
        ];
    }

    /**
     * @param  array<string, mixed>  $input
     * @param  list<string>  $fields
     * @param  array<string, mixed>  $issueAttributes
     */
    #[DataProvider('invalidInput')]
    public function test_invalid_input_gets_the_same_errors_everywhere(array $input, array $fields, array $issueAttributes = []): void
    {
        $input = $this->withUsers($input);
        $issue = $this->issue($issueAttributes);
        $before = $this->state($issue);

        $webErrors = $this->web($issue, $input)->assertSessionHasErrors($fields)
            ->getSession()->get('errors')->getBag('default')->getMessages();
        $apiErrors = $this->api($issue, $input)->assertUnprocessable()->json('errors');
        $mcpError = $this->mcpError($this->mcp($issue, $input));

        $this->assertSame($fields, array_keys($webErrors));
        $this->assertSame($webErrors, $apiErrors);
        $this->assertSame('invalid_arguments', $mcpError['code']);
        $this->assertSame(collect($apiErrors)->flatten()->implode(' '), $mcpError['message']);

        $this->assertSame($before, $this->state($issue));
        $this->assertSame(0, $issue->activity()->count());
    }

    /**
     * @param  array<string, mixed>  $input
     * @param  array<string, mixed>  $expected
     * @param  array<string, mixed>  $issueAttributes
     */
    #[DataProvider('validInput')]
    public function test_valid_input_gives_the_same_state_everywhere(array $input, array $expected, array $issueAttributes = []): void
    {
        $input = $this->withUsers($input);
        $expected = $this->withUsers($expected);
        $issues = ['web' => $this->issue($issueAttributes), 'api' => $this->issue($issueAttributes), 'mcp' => $this->issue($issueAttributes)];

        $this->web($issues['web'], $input)->assertRedirect()->assertSessionHasNoErrors();
        $this->api($issues['api'], $input)->assertOk();
        $this->assertFalse($this->mcpIsError($this->mcp($issues['mcp'], $input)), 'The MCP tool returned an error.');

        foreach ($issues as $entryPoint => $issue) {
            $this->assertSame($expected, array_intersect_key($this->state($issue), $expected), $entryPoint);
            $this->assertSame($this->state($issues['web']), $this->state($issue), $entryPoint);
            $this->assertSame($this->activity($issues['web']), $this->activity($issue), $entryPoint);
        }
    }

    /**
     * @param  array<string, mixed>  $attributes
     */
    private function issue(array $attributes): Issue
    {
        return Issue::factory()->for($this->project)->create($this->withUsers($attributes) + ['last_release' => '2026.12.3']);
    }

    /**
     * Replaces the user names of the data set with user ids.
     *
     * @param  array<string, mixed>  $values
     * @return array<string, mixed>
     */
    private function withUsers(array $values): array
    {
        foreach (['assignee_id', 'assigned_user_id'] as $key) {
            if (is_string($values[$key] ?? null)) {
                $values[$key] = match ($values[$key]) {
                    'member' => $this->user('member@example.com', member: true)->id,
                    'outsider' => $this->user('outsider@example.com', member: false)->id,
                    'missing' => 999999,
                };
            }
        }

        return $values;
    }

    private function user(string $email, bool $member): User
    {
        $user = User::query()->firstWhere('email', $email);

        if ($user === null) {
            $user = User::factory()->create(['email' => $email]);

            if ($member) {
                $this->organization->users()->attach($user, ['role' => Organization::ROLE_MEMBER]);
            }
        }

        return $user;
    }

    /**
     * @return array{status: string, resolved_in_release: string|null, muted_until: string|null, assigned_user_id: int|null}
     */
    private function state(Issue $issue): array
    {
        $fresh = Issue::query()->findOrFail($issue->id);

        return [
            'status' => $fresh->status->value,
            'resolved_in_release' => $fresh->resolved_in_release,
            'muted_until' => $fresh->muted_until?->utc()->format('Y-m-d H:i:s'),
            'assigned_user_id' => $fresh->assigned_user_id,
        ];
    }

    /**
     * @return list<array{type: string, data: mixed}>
     */
    private function activity(Issue $issue): array
    {
        return $issue->activity()->orderBy('id')->get()
            ->map(fn (IssueActivity $activity): array => ['type' => $activity->type, 'data' => $activity->data])->all();
    }

    /**
     * @param  array<string, mixed>  $input
     */
    private function web(Issue $issue, array $input): HttpResponse
    {
        $endpoint = array_key_exists('status', $input) ? 'status' : 'assignee';

        return $this->actingAs($this->user)->post("/projects/{$this->project->id}/issues/{$issue->id}/{$endpoint}", $input);
    }

    /**
     * @param  array<string, mixed>  $input
     */
    private function api(Issue $issue, array $input): HttpResponse
    {
        Sanctum::actingAs($this->user, [TokenAbilities::ISSUES_WRITE]);

        return $this->patchJson("/api/v1/issues/{$issue->id}", $input);
    }

    /**
     * @param  array<string, mixed>  $input
     */
    private function mcp(Issue $issue, array $input): McpResponse
    {
        $tool = match ($input['status'] ?? null) {
            'resolved' => ResolveIssueTool::class,
            'muted' => MuteIssueTool::class,
            'unresolved' => UnresolveIssueTool::class,
            null => AssignIssueTool::class,
        };
        $arguments = ['issue_id' => $issue->id] + array_diff_key($input, ['status' => true]);
        $user = $this->user->withAccessToken($this->user->createToken('agent', [TokenAbilities::ISSUES_WRITE])->accessToken);

        return RustybarServer::actingAs($user)->tool($tool, $arguments);
    }

    /**
     * @return array<string, mixed>
     */
    private function mcpResult(McpResponse $response): array
    {
        return (fn () => $this->response->toArray())->call($response);
    }

    private function mcpIsError(McpResponse $response): bool
    {
        $raw = $this->mcpResult($response);

        return isset($raw['error']) || (bool) ($raw['result']['isError'] ?? false);
    }

    /**
     * @return array{code: string, message: string, fix: string}
     */
    private function mcpError(McpResponse $response): array
    {
        $this->assertTrue($this->mcpIsError($response), 'The MCP tool did not return an error.');

        return json_decode($this->mcpResult($response)['result']['content'][0]['text'], true)['error'];
    }
}
