<?php

namespace App\Mcp\Admin\Tools;

use App\Mcp\Admin\AdminTool;
use App\Support\Instance\Projects;
use Illuminate\Contracts\JsonSchema\JsonSchema;
use InvalidArgumentException;
use Laravel\Mcp\Request;
use Laravel\Mcp\Response;
use Laravel\Mcp\Server\Attributes\Description;
use Laravel\Mcp\Server\Attributes\Name;
use Laravel\Mcp\Server\Attributes\Title;
use Laravel\Mcp\Server\Tools\Annotations\IsDestructive;
use Laravel\Mcp\Server\Tools\Annotations\IsIdempotent;
use Laravel\Mcp\Server\Tools\Annotations\IsOpenWorld;
use Laravel\Mcp\Server\Tools\Annotations\IsReadOnly;

#[Name('create-project')]
#[Title('Create a project')]
#[Description('Creates a project with a Sentry key, a Rollbar server token, a Rollbar browser token and a "New issues" alert rule, and returns the Sentry DSN and the Rollbar endpoint and access token. The default organization is the organization of the first owner. Set the DSN in the Sentry SDK of the app, or the endpoint and token in its Rollbar SDK. Each call creates a new project.')]
#[IsReadOnly(false)]
#[IsDestructive(false)]
#[IsIdempotent(false)]
#[IsOpenWorld(false)]
class CreateProjectTool extends AdminTool
{
    public function handle(Request $request, Projects $projects): Response
    {
        return $this->audited($request, function () use ($request, $projects): Response {
            $input = $request->validate([
                'name' => ['required', 'string', 'max:255'],
                'platform' => ['nullable', 'string', 'max:32'],
                'organization' => ['nullable', 'string', 'max:255'],
            ]);

            $organization = Projects::organization($input['organization'] ?? null);

            if (! $organization) {
                return self::error('organization_not_found', 'The organization does not exist.', 'Call `list-projects` to read the organization slugs, or run php artisan rustybar:install first.');
            }

            try {
                $project = $projects->create($organization, $input['name'], $input['platform'] ?? null);
            } catch (InvalidArgumentException $exception) {
                return self::error('invalid_project', $exception->getMessage(), 'Correct the arguments and call the tool again.');
            }

            return self::ok(['project' => Projects::describe($project->fresh() ?? $project)]);
        });
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [
            'name' => $schema->string()->description('The name of the project, for example "Billing API".')->required(),
            'platform' => $schema->string()->description('The Sentry platform, for example php, javascript, node or python.'),
            'organization' => $schema->string()->description('The id or slug of the organization. The default is the organization of the first owner.'),
        ];
    }
}
