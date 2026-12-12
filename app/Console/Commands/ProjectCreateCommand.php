<?php

namespace App\Console\Commands;

use App\Console\Commands\Concerns\WritesJsonOutput;
use App\Support\Instance\Projects;
use Illuminate\Console\Command;
use InvalidArgumentException;

/**
 * Creates a project with a Sentry key, a Rollbar server token, a Rollbar
 * browser token and a "New issues" alert rule. It returns the DSN and the
 * server token, so an SDK can send events at once.
 */
class ProjectCreateCommand extends Command
{
    use WritesJsonOutput;

    protected $signature = 'rustybar:project:create
        {--name= : The name of the project}
        {--platform= : The Sentry platform, for example php, javascript, node or python}
        {--organization= : The id or slug of the organization. The default is the organization of the first owner}
        {--json : Write one JSON object to stdout}';

    protected $description = 'Create a project and print its DSN and Rollbar token';

    public function handle(Projects $projects): int
    {
        $name = trim((string) $this->option('name'));

        if ($name === '') {
            return $this->failWith(self::EXIT_BAD_INPUT, 'missing_option', 'Give the project a name with --name.', 'Run the command again with --name="My app".');
        }

        $organization = Projects::organization($this->option('organization'));

        if (! $organization) {
            return $this->option('organization') !== null
                ? $this->failWith(self::EXIT_BAD_INPUT, 'organization_not_found', "No organization has the id or slug {$this->option('organization')}.", 'Run php artisan rustybar:project:list to see the organizations.')
                : $this->failWith(self::EXIT_BAD_INPUT, 'no_organization', 'This instance has no organization.', 'Run php artisan rustybar:install first.');
        }

        try {
            $project = $projects->create($organization, $name, $this->option('platform'));
        } catch (InvalidArgumentException $exception) {
            return $this->failWith(self::EXIT_BAD_INPUT, 'invalid_project', $exception->getMessage(), 'Correct the option and run the command again.');
        }

        $data = ['project' => Projects::describe($project->fresh() ?? $project)];

        if (! $this->wantsJson()) {
            $this->components->info("Created the project \"{$project->name}\" in {$organization->name}.");
            $this->line('  Sentry DSN: '.$data['project']['dsn']);
            $this->line('  Rollbar access token: '.$data['project']['rollbar']['access_token']);
            $this->line('  Rollbar endpoint (rollbar-php, rollbar-laravel, pyrollbar): '.$data['project']['rollbar']['endpoint']);
            $this->line('  Rollbar endpoint (rollbar.js): '.$data['project']['rollbar']['item_url']);
        }

        return $this->respond(self::EXIT_OK, $data);
    }
}
