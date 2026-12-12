<?php

namespace Tests\Unit\Support;

use App\Enums\IssueStatus;
use App\Support\IssueStateChange;
use Carbon\CarbonImmutable;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Validator;
use Illuminate\Validation\ValidationException;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;

/**
 * One rule set for a change of issue state. The web, the API and the MCP
 * tools validate with IssueStateChange::rules() and build the change with
 * IssueStateChange::from().
 */
class IssueStateChangeTest extends TestCase
{
    protected function setUp(): void
    {
        parent::setUp();

        Carbon::setTestNow('2026-12-11 10:00:00');
    }

    /**
     * @param  array<string, mixed>  $input
     * @return array<string, list<string>>
     */
    private function errors(array $input): array
    {
        return Validator::make($input, IssueStateChange::rules())->errors()->toArray();
    }

    /**
     * @return array<string, array{0: array<string, mixed>}>
     */
    public static function validInput(): array
    {
        return [
            'resolve' => [['status' => 'resolved']],
            'resolve in a release' => [['status' => 'resolved', 'in_release' => '2026.12.3']],
            'resolve in the next release' => [['status' => 'resolved', 'in_next_release' => true]],
            'unresolve' => [['status' => 'unresolved']],
            'mute' => [['status' => 'muted']],
            'mute until a time' => [['status' => 'muted', 'muted_until' => '2026-12-12T10:00:00Z']],
            'assign' => [['assignee_id' => 7]],
            'unassign' => [['assignee_id' => null]],
            'status and assignee' => [['status' => 'resolved', 'assignee_id' => 7]],
        ];
    }

    /**
     * @param  array<string, mixed>  $input
     */
    #[DataProvider('validInput')]
    public function test_the_rules_accept_valid_input(array $input): void
    {
        $this->assertSame([], $this->errors($input));
    }

    /**
     * @return array<string, array{0: array<string, mixed>, 1: string}>
     */
    public static function invalidInput(): array
    {
        return [
            'unknown status' => [['status' => 'deleted'], 'status'],
            'old web value' => [['status' => 'resolved_next_release'], 'status'],
            'release too long' => [['status' => 'resolved', 'in_release' => str_repeat('a', 201)], 'in_release'],
            'next release not a boolean' => [['status' => 'resolved', 'in_next_release' => 'soon'], 'in_next_release'],
            'mute end not a date' => [['status' => 'muted', 'muted_until' => 'tomorrow-ish'], 'muted_until'],
            'mute end in the past' => [['status' => 'muted', 'muted_until' => '2026-12-11T09:59:59Z'], 'muted_until'],
            'mute end now' => [['status' => 'muted', 'muted_until' => '2026-12-11T10:00:00Z'], 'muted_until'],
            'assignee not an integer' => [['assignee_id' => 'abc'], 'assignee_id'],
        ];
    }

    /**
     * @param  array<string, mixed>  $input
     */
    #[DataProvider('invalidInput')]
    public function test_the_rules_refuse_invalid_input(array $input, string $field): void
    {
        $this->assertArrayHasKey($field, $this->errors($input));
    }

    public function test_a_release_and_the_next_release_are_mutually_exclusive(): void
    {
        $errors = $this->errors(['status' => 'resolved', 'in_release' => '2026.12.3', 'in_next_release' => true]);

        $this->assertArrayHasKey('in_release', $errors);
        $this->assertArrayHasKey('in_next_release', $errors);
    }

    public function test_from_builds_a_resolve_in_a_release(): void
    {
        $change = IssueStateChange::from(['status' => 'resolved', 'in_release' => ' 2026.12.3 ']);

        $this->assertSame(IssueStatus::Resolved, $change->status);
        $this->assertSame('2026.12.3', $change->inRelease);
        $this->assertFalse($change->inNextRelease);
        $this->assertFalse($change->changesAssignee);
    }

    public function test_from_reads_an_empty_release_as_no_release(): void
    {
        $this->assertNull(IssueStateChange::from(['status' => 'resolved', 'in_release' => '  '])->inRelease);
    }

    public function test_from_builds_a_resolve_in_the_next_release(): void
    {
        $change = IssueStateChange::from(['status' => 'resolved', 'in_next_release' => '1']);

        $this->assertTrue($change->inNextRelease);
        $this->assertNull($change->inRelease);
    }

    public function test_from_keeps_the_release_fields_only_for_a_resolve(): void
    {
        $change = IssueStateChange::from(['status' => 'unresolved', 'in_release' => '2026.12.3', 'in_next_release' => true]);

        $this->assertNull($change->inRelease);
        $this->assertFalse($change->inNextRelease);
    }

    public function test_from_reads_the_mute_end_as_utc_to_the_second(): void
    {
        $change = IssueStateChange::from(['status' => 'muted', 'muted_until' => '2026-12-12T12:30:15.250+02:00']);

        $this->assertInstanceOf(CarbonImmutable::class, $change->mutedUntil);
        $this->assertSame('2026-12-12T10:30:15Z', $change->mutedUntil->format('Y-m-d\TH:i:s\Z'));
    }

    public function test_from_keeps_the_mute_end_only_for_a_mute(): void
    {
        $this->assertNull(IssueStateChange::from(['status' => 'resolved', 'muted_until' => '2026-12-12T10:00:00Z'])->mutedUntil);
    }

    public function test_the_assignee_has_three_states(): void
    {
        $notSent = IssueStateChange::from(['status' => 'resolved']);
        $this->assertFalse($notSent->changesAssignee);
        $this->assertNull($notSent->assigneeId);

        $removed = IssueStateChange::from(['assignee_id' => null]);
        $this->assertTrue($removed->changesAssignee);
        $this->assertNull($removed->assigneeId);
        $this->assertNull($removed->status);

        $assigned = IssueStateChange::from(['assignee_id' => '7']);
        $this->assertTrue($assigned->changesAssignee);
        $this->assertSame(7, $assigned->assigneeId);
    }

    public function test_from_refuses_input_with_no_status_and_no_assignee(): void
    {
        try {
            IssueStateChange::from(['in_release' => '2026.12.3']);
            $this->fail('from() accepted a change with no status and no assignee.');
        } catch (ValidationException $exception) {
            $this->assertSame(['status'], array_keys($exception->errors()));
        }
    }
}
