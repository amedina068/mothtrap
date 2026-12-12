<?php

namespace App\Support\Instance;

use App\Actions\Projects\CreateProject;
use App\Enums\IssueStatus;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\User;
use App\Support\ServerTokens;
use Illuminate\Support\Carbon;
use InvalidArgumentException;

/**
 * Finds, creates and describes projects for the CLI and the instance-admin
 * MCP server. The project is the target of an SDK: its DSN and its Rollbar
 * token are in each description.
 */
class Projects
{
    /** A Sentry platform name, for example php, javascript or python. */
    public const PLATFORM_PATTERN = '/^[a-z0-9][a-z0-9._-]{0,31}$/';

    public function __construct(private CreateProject $createProject) {}

    /**
     * @throws InvalidArgumentException when the name or the platform is not valid
     */
    public function create(Organization $organization, string $name, ?string $platform = null): Project
    {
        $name = trim($name);
        $platform = $platform === null || trim($platform) === '' ? null : strtolower(trim($platform));

        if ($name === '' || mb_strlen($name) > 255) {
            throw new InvalidArgumentException('The project name must have 1 to 255 characters.');
        }

        if ($platform !== null && ! preg_match(self::PLATFORM_PATTERN, $platform)) {
            throw new InvalidArgumentException("The platform \"{$platform}\" is not valid. Use a Sentry platform name, for example php, javascript, node or python.");
        }

        return $this->createProject->handle($organization, $name, $platform);
    }

    /**
     * An organization by id or slug. With no reference, the first
     * organization of the first owner, or else the first organization.
     */
    public static function organization(?string $reference): ?Organization
    {
        $reference = trim((string) $reference);

        if ($reference !== '') {
            return Organization::query()
                ->where(fn ($query) => ctype_digit($reference)
                    ? $query->whereKey((int) $reference)
                    : $query->where('slug', $reference))
                ->first();
        }

        $owner = User::query()->where('is_owner', true)->orderBy('id')->first();

        return $owner?->organizations()->orderBy('organizations.id')->first()
            ?? Organization::query()->orderBy('id')->first();
    }

    /**
     * A project by id, by slug, or by `organization-slug/project-slug`. A slug
     * that two organizations use returns the oldest project.
     */
    public static function find(string $reference): ?Project
    {
        $reference = trim($reference);

        if (ctype_digit($reference)) {
            return Project::query()->find((int) $reference);
        }

        $query = Project::query()->orderBy('id');

        if (str_contains($reference, '/')) {
            [$organization, $project] = explode('/', $reference, 2);

            return $query->where('slug', $project)
                ->whereHas('organization', fn ($organizations) => $organizations->where('slug', $organization))
                ->first();
        }

        return $query->where('slug', $reference)->first();
    }

    /**
     * The values that an SDK needs to send events to the project:
     * `Project::connectionDetails()`, the same object as the REST API.
     *
     * @return array{id: int, name: string, slug: string, dsn: string|null, rollbar: array{endpoint: string, item_url: string, access_token: string|null}}
     */
    public static function sdk(Project $project): array
    {
        return $project->connectionDetails();
    }

    /**
     * @return array{endpoint: string, item_url: string}
     */
    public static function rollbarUrls(): array
    {
        return Project::rollbarUrls();
    }

    /**
     * The fields of a project that an agent needs, with the values that an
     * SDK needs. With a viewer, the Rollbar server token is masked when the
     * viewer cannot see it (ServerTokens). The CLI and the instance-admin
     * server give no viewer.
     *
     * @return array<string, mixed>
     */
    public static function describe(Project $project, ?User $viewer = null): array
    {
        $organization = $project->organization;
        $lastSeen = $project->issues()->max('last_seen');

        return [
            ...($viewer === null ? self::sdk($project) : ServerTokens::connection($project, $viewer)),
            'platform' => $project->platform,
            'organization' => $organization ? ['id' => $organization->id, 'name' => $organization->name, 'slug' => $organization->slug] : null,
            'unresolved_issues' => $project->issues()->where('status', IssueStatus::Unresolved)->count(),
            'last_seen' => $lastSeen ? Carbon::parse($lastSeen)->toIso8601String() : null,
            'created_at' => $project->created_at?->toIso8601String(),
        ];
    }

    /**
     * The keys of a project. A Sentry key has its DSN.
     *
     * @return list<array<string, mixed>>
     */
    public static function keys(Project $project): array
    {
        return array_values($project->keys()->orderBy('id')->get()->map(fn (ProjectKey $key): array => [
            'id' => $key->id,
            'name' => $key->name,
            'kind' => $key->kind,
            'public_key' => $key->public_key,
            'scope' => $key->scope,
            'is_active' => $key->is_active,
            'dsn' => $key->dsn(),
            'rate_limit_per_minute' => $key->rate_limit_per_minute,
            'last_used_at' => $key->last_used_at?->toIso8601String(),
        ])->all());
    }
}
