<?php

namespace App\Support;

use App\Enums\IssueStatus;
use Carbon\CarbonImmutable;
use Illuminate\Validation\Rule;
use Illuminate\Validation\ValidationException;

/**
 * One change of the state of an issue: the status, the release of a
 * resolve, the end of a mute and the assignee. The web, the API and the MCP
 * tools validate the input with rules() and build the change with from().
 * App\Actions\Issues\ChangeIssueState applies it.
 *
 * The assignee has three states. If changesAssignee is false, the change
 * keeps the assignee. If it is true, assigneeId is the new assignee, or
 * null to remove the assignee.
 */
final readonly class IssueStateChange
{
    private function __construct(
        public ?IssueStatus $status,
        public ?string $inRelease,
        public bool $inNextRelease,
        public ?CarbonImmutable $mutedUntil,
        public bool $changesAssignee,
        public ?int $assigneeId,
    ) {}

    /**
     * @return array{
     *     status: list<mixed>,
     *     in_release: list<string>,
     *     in_next_release: list<string>,
     *     muted_until: list<string>,
     *     assignee_id: list<string>,
     * }
     */
    public static function rules(): array
    {
        return [
            'status' => ['sometimes', 'required', Rule::enum(IssueStatus::class)],
            'in_release' => ['nullable', 'string', 'max:200', 'prohibits:in_next_release'],
            'in_next_release' => ['sometimes', 'boolean', 'prohibits:in_release'],
            'muted_until' => ['nullable', 'date', 'after:now'],
            'assignee_id' => ['sometimes', 'nullable', 'integer'],
        ];
    }

    /**
     * Builds the change from input that passed rules(). The release fields
     * count only for `resolved`, and muted_until counts only for `muted`.
     *
     * @param  array{
     *     status?: string|null,
     *     in_release?: string|null,
     *     in_next_release?: bool|int|string|null,
     *     muted_until?: string|null,
     *     assignee_id?: int|string|null,
     * }  $input
     *
     * @throws ValidationException when the input has no status and no assignee_id.
     */
    public static function from(array $input): self
    {
        if (! array_key_exists('status', $input) && ! array_key_exists('assignee_id', $input)) {
            throw ValidationException::withMessages(['status' => 'Send status, assignee_id, or both.']);
        }

        $status = isset($input['status']) ? IssueStatus::from($input['status']) : null;
        $resolves = $status === IssueStatus::Resolved;
        $mutedUntil = $status === IssueStatus::Muted ? ($input['muted_until'] ?? null) : null;

        return new self(
            status: $status,
            inRelease: $resolves ? (trim($input['in_release'] ?? '') ?: null) : null,
            inNextRelease: $resolves && filter_var($input['in_next_release'] ?? false, FILTER_VALIDATE_BOOLEAN),
            mutedUntil: $mutedUntil === null ? null : CarbonImmutable::parse($mutedUntil)->utc()->startOfSecond(),
            changesAssignee: array_key_exists('assignee_id', $input),
            assigneeId: isset($input['assignee_id']) ? (int) $input['assignee_id'] : null,
        );
    }
}
