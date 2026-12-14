<?php

namespace App\Mcp\Tools;

use App\Actions\Issues\ChangeIssueState;
use App\Enums\IssueStatus;
use App\Models\User;
use App\Support\IssueStateChange;
use App\Support\TokenAbilities;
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

#[Name('resolve-issue')]
#[Title('Resolve an issue')]
#[Description('Marks an issue as resolved, the same as the Resolve button of the dashboard. Call it after the fix is merged or deployed. Give in_release with the release version that has the fix: then only an event from another release reopens the issue as a regression. Give in_next_release true to resolve it in the latest release that the issue saw. Give one of the two, not both. Without them, the next event reopens it. unresolve-issue reverts this change.')]
#[IsReadOnly(false)]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class ResolveIssueTool extends ProductTool
{
    public function ability(): string
    {
        return TokenAbilities::ISSUES_WRITE;
    }

    public function handle(Request $request, ChangeIssueState $changeState): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request, $changeState): Response|ResponseFactory {
            $fields = ['in_release', 'in_next_release'];
            $input = self::validateArguments($request, ['issue_id' => ['required', 'integer']] + Arr::only(IssueStateChange::rules(), $fields));
            $issue = self::findIssue($user, (int) $input['issue_id']);

            if (! $issue) {
                return self::issueNotFound((int) $input['issue_id']);
            }

            $change = IssueStateChange::from(['status' => IssueStatus::Resolved->value] + Arr::only($input, $fields));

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
            'in_release' => $schema->string()->description('The release version that has the fix, for example 2026.12.2. list-releases lists the versions.'),
            'in_next_release' => $schema->boolean()->description('True resolves the issue in its latest release. Do not send it with in_release.'),
        ];
    }
}
