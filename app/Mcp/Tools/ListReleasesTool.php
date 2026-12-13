<?php

namespace App\Mcp\Tools;

use App\Models\Release;
use App\Models\User;
use App\Support\IssueDetail;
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

#[Name('list-releases')]
#[Title('List releases')]
#[Description('Lists the releases of one project, the newest first: the version, the deploy time and the count of new issues (the issues that the release saw first). Use a version as in_release of resolve-issue, or as the release filter of list-issues.')]
#[IsReadOnly]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class ListReleasesTool extends ProductTool
{
    public function ability(): string
    {
        return TokenAbilities::RELEASES_READ;
    }

    public function handle(Request $request): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request): Response|ResponseFactory {
            $input = self::validateArguments($request, [
                'project' => ['required', 'string', 'max:255'],
                'per_page' => ['nullable', 'integer'],
                'cursor' => ['nullable', 'string'],
            ]);

            $project = self::findProject($user, $input['project']);

            if (! $project) {
                return self::projectNotFound($input['project']);
            }

            $page = Page::cursorPaginate($project->releases()->getQuery()->orderByDesc('id'), Page::perPage($input['per_page'] ?? null), $input['cursor'] ?? null);
            $releases = collect($page->items());
            $newIssues = $project->issues()
                ->whereIn('first_release', $releases->pluck('version'))
                ->selectRaw('first_release, count(*) as aggregate')
                ->groupBy('first_release')
                ->pluck('aggregate', 'first_release');

            return self::ok(['project' => ['id' => $project->id, 'slug' => $project->slug]]
                + Page::fromCursor($page, $releases->map(fn (Release $release): array => [
                    'version' => $release->version,
                    'released_at' => IssueDetail::time($release->released_at),
                    'created_at' => IssueDetail::time($release->created_at),
                    'new_issues' => (int) ($newIssues[$release->version] ?? 0),
                ])->all()));
        });
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [
            'project' => $schema->string()->description('The project id or slug from list-projects.')->required(),
            'per_page' => $schema->integer()->description('The page size, from 1 to 100. The default is 25.'),
            'cursor' => $schema->string()->description('The meta.next_cursor or meta.prev_cursor value of the last call. Send it to read that page.'),
        ];
    }
}
