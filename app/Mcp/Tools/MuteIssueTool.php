<?php

namespace App\Mcp\Tools;

use App\Actions\Issues\ChangeIssueState;
use App\Enums\IssueStatus;
use App\Models\User;
use App\Support\IssueDetail;
use App\Support\IssueStateChange;
use App\Support\TokenAbilities;
use Carbon\CarbonImmutable;
use Illuminate\Contracts\JsonSchema\JsonSchema;
use Illuminate\Support\Arr;
use Laravel\Mcp\Request;
use Laravel\Mcp\Response;
use Laravel\Mcp\ResponseFactory;
use Laravel\Mcp\Server\Attributes\Description;
use Laravel\Mcp\Server\Attributes\Name;
use Laravel\Mcp\Server\Attributes\Title;
use Laravel\Mcp\Server\Tools\Annotations\IsDestructive;
use Laravel\Mcp\Server\Tools\Annotations\IsIdempotent;
use Laravel\Mcp\Server\Tools\Annotations\IsOpenWorld;
use Laravel\Mcp\Server\Tools\Annotations\IsReadOnly;

#[Name('mute-issue')]
#[Title('Mute an issue')]
#[Description('Mutes an issue: its events still count, but it sends no alert. Use it for a known error that nobody can fix now. Give for_hours or muted_until to mute it for a time. Without them, the issue stays muted until unresolve-issue.')]
#[IsReadOnly(false)]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class MuteIssueTool extends ProductTool
{
    public function ability(): string
    {
        return TokenAbilities::ISSUES_WRITE;
    }

    public function handle(Request $request, ChangeIssueState $changeState): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request, $changeState): Response|ResponseFactory {
            // `until` was the old name of muted_until. A call that still sends
            // it gets an error, so the issue does not stay muted with no end.
            $input = self::validateArguments($request, [
                'issue_id' => ['required', 'integer'],
                'until' => ['prohibited'],
                'for_hours' => ['nullable', 'integer', 'min:1', 'max:8760', 'prohibits:muted_until'],
            ] + Arr::only(IssueStateChange::rules(), ['muted_until']), ['until.prohibited' => 'Use muted_until.']);

            $issue = self::findIssue($user, (int) $input['issue_id']);

            if (! $issue) {
                return self::issueNotFound((int) $input['issue_id']);
            }

            $mutedUntil = isset($input['for_hours'])
                ? IssueDetail::time(CarbonImmutable::now()->addHours((int) $input['for_hours']))
                : $input['muted_until'] ?? null;
            $change = IssueStateChange::from(['status' => IssueStatus::Muted->value, 'muted_until' => $mutedUntil]);

            return self::ok(['issue' => self::summary($changeState->handle($issue, $user, $change))]);
        });
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [
            'issue_id' => $schema->integer()->description('The id from list-issues.')->required(),
            'for_hours' => $schema->integer()->description('Mute for this many hours (1 to 8760). Do not send it with muted_until.'),
            'muted_until' => $schema->string()->description('Mute until this time in the future, in ISO 8601, for example 2026-12-31T00:00:00Z.'),
        ];
    }
}
