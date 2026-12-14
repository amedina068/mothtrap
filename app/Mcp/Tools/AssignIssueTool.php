<?php

namespace App\Mcp\Tools;

use App\Actions\Issues\ChangeIssueState;
use App\Actions\Issues\ResolveAssignee;
use App\Models\User;
use App\Support\IssueStateChange;
use App\Support\TokenAbilities;
use Illuminate\Contracts\JsonSchema\JsonSchema;
use Illuminate\Support\Arr;
use Illuminate\Validation\ValidationException;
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

#[Name('assign-issue')]
#[Title('Assign an issue')]
#[Description('Assigns an issue to a member of the organization of its project. Give assignee_id (the user id) or assignee_email, not both. Give neither, or a null assignee_id, to remove the assignee. The assignee must already be a member of the organization.')]
#[IsReadOnly(false)]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class AssignIssueTool extends ProductTool
{
    public function ability(): string
    {
        return TokenAbilities::ISSUES_WRITE;
    }

    public function handle(Request $request, ChangeIssueState $changeState): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request, $changeState): Response|ResponseFactory {
            $input = self::validateArguments($request, [
                'issue_id' => ['required', 'integer'],
                'assignee_email' => ['nullable', 'string', 'max:255', 'prohibits:assignee_id'],
            ] + Arr::only(IssueStateChange::rules(), ['assignee_id']));

            $issue = self::findIssue($user, (int) $input['issue_id']);

            if (! $issue) {
                return self::issueNotFound((int) $input['issue_id']);
            }

            $email = trim((string) ($input['assignee_email'] ?? ''));
            $assigneeId = $email === ''
                ? ($input['assignee_id'] ?? null)
                : ($issue->project->organization->users()->where('email', $email)->value('users.id')
                    ?? throw ValidationException::withMessages(['assignee_id' => ResolveAssignee::NOT_A_MEMBER]));
            $change = IssueStateChange::from(['assignee_id' => $assigneeId]);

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
            'assignee_id' => $schema->integer()->description('The user id of the member. Null removes the assignee.'),
            'assignee_email' => $schema->string()->description('The email of the member. Do not send it with assignee_id.'),
        ];
    }
}
