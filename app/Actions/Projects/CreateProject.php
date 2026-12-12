<?php

namespace App\Actions\Projects;

use App\Enums\SignalKind;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use Illuminate\Support\Facades\DB;

/**
 * Creates a project with a Sentry key, a Rollbar server token and a Rollbar
 * browser token, so an SDK can send events at once. The browser snippet uses
 * the browser token, so the server token never goes to a browser.
 *
 * A new project also gets a "New issues" alert rule with no channel. The
 * project, the keys and the rule are one transaction, so a failed insert
 * leaves no project.
 *
 * A DSN is public by design, so a new project accepts at most 1,000 events
 * each minute. An admin can change the limit on the settings page. The keys
 * get no own limit, so a higher project limit applies to every key.
 */
class CreateProject
{
    public const DEFAULT_RATE_LIMIT_PER_MINUTE = 1000;

    public const DEFAULT_ALERT_RULE = 'New issues';

    public function handle(Organization $organization, string $name, ?string $platform = null): Project
    {
        return DB::transaction(function () use ($organization, $name, $platform): Project {
            $project = $organization->projects()->make([
                'name' => $name,
                'slug' => Project::uniqueSlug($organization->id, $name),
                'platform' => $platform,
            ]);
            $project->forceFill(['rate_limit_per_minute' => self::DEFAULT_RATE_LIMIT_PER_MINUTE])->save();

            $project->keys()->create([
                'name' => 'Default',
                'kind' => ProjectKey::KIND_SENTRY,
                'public_key' => ProjectKey::newPublicKey(),
            ]);

            $project->keys()->create([
                'name' => 'Default server token',
                'kind' => ProjectKey::KIND_ROLLBAR,
                'public_key' => ProjectKey::newPublicKey(),
                'scope' => ProjectKey::SCOPE_POST_SERVER_ITEM,
            ]);

            $project->keys()->create([
                'name' => 'Default browser token',
                'kind' => ProjectKey::KIND_ROLLBAR,
                'public_key' => ProjectKey::newPublicKey(),
                'scope' => ProjectKey::SCOPE_POST_CLIENT_ITEM,
            ]);

            $project->alertRules()->create([
                'name' => self::DEFAULT_ALERT_RULE,
                'trigger' => SignalKind::NewIssue,
            ]);

            return $project;
        });
    }
}
