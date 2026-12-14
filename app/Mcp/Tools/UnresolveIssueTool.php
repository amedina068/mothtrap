<?php

namespace App\Mcp\Tools;

use App\Actions\Issues\ChangeIssueState;
use App\Enums\IssueStatus;
use App\Models\User;
use App\Support\IssueStateChange;
use App\Support\TokenAbilities;
use Illuminate\Contracts\JsonSchema\JsonSchema;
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

#[Name('unresolve-issue')]
#[Title('Unresolve an issue')]
#[Description('Sets a resolved or muted issue back to unresolved, the same as the dashboard. Use it when the fix did not work, or to undo resolve-issue or mute-issue.')]
#[IsReadOnly(false)]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class UnresolveIssueTool extends ProductTool
{
    public function ability(): string
    {
        return TokenAbilities::ISSUES_WRITE;
    }

    public function handle(Request $request, ChangeIssueState $changeState): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request, $changeState): Response|ResponseFactory {
            $input = self::validateArguments($request, ['issue_id' => ['required', 'integer']]);
            $issue = self::findIssue($user, (int) $input['issue_id']);

            if (! $issue) {
                return self::issueNotFound((int) $input['issue_id']);
            }

            $change = IssueStateChange::from(['status' => IssueStatus::Unresolved->value]);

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
        ];
    }
}
