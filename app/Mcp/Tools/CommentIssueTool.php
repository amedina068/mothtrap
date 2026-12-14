<?php

namespace App\Mcp\Tools;

use App\Actions\Issues\CommentOnIssue;
use App\Models\User;
use App\Support\IssueDetail;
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

#[Name('comment-issue')]
#[Title('Comment on an issue')]
#[Description('Adds a comment to an issue as the owner of the token. The team sees it on the issue page. Write what you found: the cause, the file and line of the fix, and the pull request. Each call adds a new comment. If a call times out, read the issue before you call it again.')]
#[IsReadOnly(false)]
#[IsDestructive(false)]
#[IsIdempotent(false)]
#[IsOpenWorld(false)]
class CommentIssueTool extends ProductTool
{
    public function ability(): string
    {
        return TokenAbilities::ISSUES_WRITE;
    }

    public function handle(Request $request, CommentOnIssue $comment): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request, $comment): Response|ResponseFactory {
            $input = self::validateArguments($request, [
                'issue_id' => ['required', 'integer'],
                'body' => ['required', 'string', 'max:10000'],
            ]);

            $issue = self::findIssue($user, (int) $input['issue_id']);

            if (! $issue) {
                return self::issueNotFound((int) $input['issue_id']);
            }

            $created = $comment->handle($issue, $user, $input['body']);

            return self::ok(['comment' => [
                'id' => $created->id,
                'issue_id' => $created->issue_id,
                'user' => ['id' => $user->id, 'name' => $user->name],
                'body' => $created->body,
                'created_at' => IssueDetail::time($created->created_at),
            ]]);
        });
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [
            'issue_id' => $schema->integer()->description('The id from list-issues.')->required(),
            'body' => $schema->string()->description('The text of the comment, up to 10000 characters.')->required(),
        ];
    }
}
