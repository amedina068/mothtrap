<?php

namespace App\Mcp\Tools;

use App\Models\Release;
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
            $input = $request->validate([
                'project' => ['required', 'string', 'max:255'],
                'limit' => ['nullable', 'integer', 'min:1', 'max:100'],
            ]);

            $project = self::findProject($user, $input['project']);

            if (! $project) {
                return self::projectNotFound($input['project']);
            }

            $releases = $project->releases()->orderByDesc('id')->limit((int) ($input['limit'] ?? 25))->get();
            $newIssues = $project->issues()
                ->whereIn('first_release', $releases->pluck('version'))
                ->selectRaw('first_release, count(*) as aggregate')
                ->groupBy('first_release')
                ->pluck('aggregate', 'first_release');

            return self::ok([
                'project' => ['id' => $project->id, 'slug' => $project->slug],
                'releases' => $releases->map(fn (Release $release): array => [
                    'version' => $release->version,
                    'released_at' => IssueDetail::time($release->released_at),
                    'created_at' => IssueDetail::time($release->created_at),
                    'new_issues' => (int) ($newIssues[$release->version] ?? 0),
                ])->values()->all(),
            ]);
        });
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [
            'project' => $schema->string()->description('The project id or slug from list-projects.')->required(),
            'limit' => $schema->integer()->description('The maximum number of releases (1 to 100, default 25).'),
        ];
    }
}
