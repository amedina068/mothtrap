<?php

namespace App\Models;

use Database\Factories\ProjectFactory;
use Illuminate\Database\Eloquent\Attributes\Fillable;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Support\Carbon;
use Illuminate\Support\Str;

/**
 * A project receives the events of one app. Its id is the project id in the
 * Sentry DSN. docs/schema.md lists the columns that the Rust ingest reads.
 *
 * @property int $id
 * @property int $organization_id
 * @property int|null $team_id
 * @property string $name
 * @property string $slug
 * @property string|null $platform
 * @property int $grouping_version
 * @property bool $scrub_defaults
 * @property array<int, mixed>|null $scrub_rules
 * @property int|null $rate_limit_per_minute
 * @property int $event_retention_days
 * @property Carbon|null $created_at
 * @property Carbon|null $updated_at
 */
#[Fillable(['organization_id', 'team_id', 'name', 'slug', 'platform'])]
class Project extends Model
{
    /** @use HasFactory<ProjectFactory> */
    use HasFactory;

    /**
     * @return array<string, string>
     */
    protected function casts(): array
    {
        return [
            'grouping_version' => 'integer',
            'scrub_defaults' => 'boolean',
            'scrub_rules' => 'array',
            'rate_limit_per_minute' => 'integer',
            'event_retention_days' => 'integer',
        ];
    }

    /**
     * @return BelongsTo<Organization, $this>
     */
    public function organization(): BelongsTo
    {
        return $this->belongsTo(Organization::class);
    }

    /**
     * @return HasMany<ProjectKey, $this>
     */
    public function keys(): HasMany
    {
        return $this->hasMany(ProjectKey::class);
    }

    /**
     * @return BelongsTo<Team, $this>
     */
    public function team(): BelongsTo
    {
        return $this->belongsTo(Team::class);
    }

    /**
     * @return HasMany<Issue, $this>
     */
    public function issues(): HasMany
    {
        return $this->hasMany(Issue::class);
    }

    /**
     * @return HasMany<Event, $this>
     */
    public function events(): HasMany
    {
        return $this->hasMany(Event::class);
    }

    /**
     * @return HasMany<Release, $this>
     */
    public function releases(): HasMany
    {
        return $this->hasMany(Release::class);
    }

    /**
     * @return HasMany<Environment, $this>
     */
    public function environments(): HasMany
    {
        return $this->hasMany(Environment::class);
    }

    /**
     * The names of the environments that are not hidden, in name order. The
     * issue filters and the alert rule choices use this list.
     *
     * @return list<string>
     */
    public function visibleEnvironmentNames(): array
    {
        return array_values($this->environments()->where('is_hidden', false)->orderBy('name')->get(['name'])
            ->map(fn (Environment $environment): string => $environment->name)->all());
    }

    /**
     * @return HasMany<AlertRule, $this>
     */
    public function alertRules(): HasMany
    {
        return $this->hasMany(AlertRule::class);
    }

    /**
     * A slug from the name that no other project of the organization uses.
     */
    public static function uniqueSlug(int $organizationId, string $name): string
    {
        $base = Str::slug($name) ?: 'project';
        $slug = $base;

        for ($suffix = 2; static::query()->where('organization_id', $organizationId)->where('slug', $slug)->exists(); $suffix++) {
            $slug = "{$base}-{$suffix}";
        }

        return $slug;
    }

    /**
     * The values that an SDK needs to send events to this project.
     *
     * The Rollbar SDKs take two forms of the URL. rollbar-php, rollbar-laravel
     * and pyrollbar take `rollbar.endpoint` (`/api/1/`) and add `item/`
     * themselves. rollbar.js takes `rollbar.item_url` (`/api/1/item/`).
     *
     * @return array{id: int, name: string, slug: string, dsn: string|null, rollbar: array{endpoint: string, item_url: string, access_token: string|null}}
     */
    public function connectionDetails(): array
    {
        $sentry = $this->keys()->where('kind', ProjectKey::KIND_SENTRY)->where('is_active', true)->orderBy('id')->first();
        $rollbar = $this->keys()
            ->where('kind', ProjectKey::KIND_ROLLBAR)
            ->where('scope', ProjectKey::SCOPE_POST_SERVER_ITEM)
            ->where('is_active', true)
            ->orderBy('id')
            ->first();

        return [
            'id' => $this->id,
            'name' => $this->name,
            'slug' => $this->slug,
            'dsn' => $sentry?->dsn(),
            'rollbar' => [
                ...self::rollbarUrls(),
                'access_token' => $rollbar?->public_key,
            ],
        ];
    }

    /**
     * The two Rollbar URLs of this instance.
     *
     * @return array{endpoint: string, item_url: string}
     */
    public static function rollbarUrls(): array
    {
        $endpoint = rtrim((string) config('app.url'), '/').'/api/1/';

        return ['endpoint' => $endpoint, 'item_url' => $endpoint.'item/'];
    }
}
