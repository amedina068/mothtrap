<?php

namespace App\Mcp\Tools;

use App\Models\Issue;
use App\Models\User;
use App\Queries\IssueSearch;
use App\Support\Page;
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

#[Name('list-issues')]
#[Title('List issues')]
#[Description('Lists the issues of one project, with the same filters as the dashboard. An issue is a group of events with the same error. The default is the unresolved issues, the most recent first. Each issue has its id, title, culprit (the function or route where the error starts), level, status, counts and releases. Then call get-issue with the id to read the stack trace and go to the code.')]
#[IsReadOnly]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class ListIssuesTool extends ProductTool
{
    /** The filter keys of IssueSearch. */
    private const FILTERS = ['status', 'level', 'environment', 'release', 'tag', 'query', 'sort'];

    public function ability(): string
    {
        return TokenAbilities::ISSUES_READ;
    }

    public function handle(Request $request): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request): Response|ResponseFactory {
            $input = self::validateArguments($request, [
                'project' => ['required', 'string', 'max:255'],
                'status' => ['nullable', 'string'],
                'level' => ['nullable'],
                'environment' => ['nullable', 'string'],
                'release' => ['nullable', 'string'],
                'tag' => ['nullable'],
                'query' => ['nullable', 'string'],
                'sort' => ['nullable', 'string'],
                'per_page' => ['nullable', 'integer'],
                'cursor' => ['nullable', 'string'],
            ]);

            $project = self::findProject($user, $input['project']);

            if (! $project) {
                return self::projectNotFound($input['project']);
            }

            $filters = array_filter(
                array_intersect_key($input, array_flip(self::FILTERS)),
                fn (mixed $value): bool => $value !== null && $value !== '',
            );
            // IssueSearch is the issue search of the dashboard and the REST API.
            $issues = Page::cursorPaginate(IssueSearch::make($project, $filters), Page::perPage($input['per_page'] ?? null), $input['cursor'] ?? null);

            return self::ok(['project' => ['id' => $project->id, 'slug' => $project->slug]]
                + Page::fromCursor($issues, collect($issues->items())->map(fn (Issue $issue): array => self::summary($issue))->all()));
        });
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [
            'project' => $schema->string()->description('The project id or slug from list-projects, or organization-slug/project-slug.')->required(),
            'status' => $schema->string()->enum(['unresolved', 'resolved', 'muted', 'all'])->description('The default is unresolved.'),
            'level' => $schema->string()->enum(['fatal', 'error', 'warning', 'info', 'debug'])->description('Show only the issues of this level.'),
            'environment' => $schema->string()->description('Show only the issues with an event in this environment, for example production.'),
            'release' => $schema->string()->description('Show only the issues with an event in this release.'),
            'tag' => $schema->array()->items($schema->string())->max(IssueSearch::MAX_TAGS)->description('Show only the issues with an event that has each tag. A tag is key:value, for example browser:Chrome. The key ends at the first colon. At most '.IssueSearch::MAX_TAGS.' tags. Key at most '.IssueSearch::MAX_TAG_KEY.' characters, value at most '.IssueSearch::MAX_TAG_VALUE.'.'),
            'query' => $schema->string()->description('Text in the title or the culprit. The case does not matter.'),
            'sort' => $schema->string()->enum(['last_seen', 'first_seen', 'events', 'users'])->description('The default is last_seen. The order is always descending.'),
            'per_page' => $schema->integer()->description('The page size, from 1 to 100. The default is 25.'),
            'cursor' => $schema->string()->description('The meta.next_cursor or meta.prev_cursor value of the last call. Send it to read that page.'),
        ];
    }
}
