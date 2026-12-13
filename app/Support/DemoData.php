<?php

namespace App\Support;

use App\Enums\Level;
use App\Enums\SignalKind;
use App\Models\AlertRule;
use App\Models\Event;
use App\Models\Issue;
use App\Models\IssueActivity;
use App\Models\IssueComment;
use App\Models\NotificationChannel;
use App\Models\Organization;
use App\Models\OrganizationInvitation;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Models\User;
use Carbon\CarbonImmutable;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;

/**
 * A demo organization with two projects and about 30 issues. The events
 * come from tests/fixtures/events with spread times, so the pages look like
 * a real instance. Each name and address uses example.com.
 */
final class DemoData
{
    public const ORGANIZATION_SLUG = 'example-demo';

    private const RELEASES = ['2026.11.4', '2026.11.5', '2026.12.0', '2026.12.1'];

    /**
     * The issues of each project: title, culprit, fixture, level, status,
     * events, users, first seen (days ago).
     *
     * @var array<string, list<array{0: string, 1: string, 2: string, 3: string, 4: string, 5: int, 6: int, 7: int}>>
     */
    private const ISSUES = [
        'Storefront' => [
            ['RuntimeException: Invoice 1042 has no customer email.', 'App\\Services\\InvoiceMailer::send', 'php-laravel-queue-job', 'error', 'unresolved', 1240, 86, 12],
            ['App\\Exceptions\\PaymentDeclined: The bank declined card [Filtered].', 'App\\Http\\Controllers\\CheckoutController::pay', 'pii-scrubbed', 'error', 'unresolved', 412, 203, 6],
            ['Illuminate\\Database\\QueryException: SQLSTATE[40001]: Serialization failure: 1213 Deadlock found', 'App\\Jobs\\SyncInventory::handle', 'php-laravel-queue-job', 'fatal', 'unresolved', 57, 0, 2],
            ['Symfony\\Component\\HttpKernel\\Exception\\NotFoundHttpException: The route api/v2/carts could not be found.', 'GET /api/v2/carts', 'pii-scrubbed', 'warning', 'unresolved', 3021, 1288, 13],
            ['Illuminate\\Http\\Client\\ConnectionException: cURL error 28: Operation timed out after 10001 milliseconds', 'App\\Services\\ShippingRates::quote', 'php-laravel-queue-job', 'error', 'unresolved', 96, 41, 4],
            ['ErrorException: Undefined array key "sku"', 'App\\Imports\\ProductImport::map', 'php-laravel-queue-job', 'error', 'unresolved', 18, 1, 1],
            ['Illuminate\\Queue\\MaxAttemptsExceededException: App\\Jobs\\SendInvoiceEmail has been attempted too many times.', 'App\\Jobs\\SendInvoiceEmail', 'php-laravel-queue-job', 'error', 'unresolved', 33, 0, 3],
            ['Retrying charge 4 of 5 for order 1042', 'billing.retry', 'message-only', 'warning', 'unresolved', 140, 12, 9],
            ['Stripe\\Exception\\RateLimitException: Request rate limit exceeded.', 'App\\Billing\\StripeGateway::refund', 'php-laravel-queue-job', 'error', 'unresolved', 9, 3, 0],
            ['TypeError: App\\Models\\Coupon::apply(): Argument #1 ($cart) must be of type App\\Models\\Cart, null given', 'App\\Http\\Controllers\\CouponController::store', 'pii-scrubbed', 'error', 'unresolved', 264, 151, 8],
            ['Illuminate\\Contracts\\Filesystem\\FileNotFoundException: File does not exist at path exports/orders-2026-12.csv', 'App\\Console\\Commands\\ExportOrders::handle', 'php-laravel-queue-job', 'error', 'resolved', 12, 0, 10],
            ['Cache store [redis] is not defined.', 'Illuminate\\Cache\\CacheManager::resolve', 'message-only', 'fatal', 'resolved', 4, 0, 11],
            ['Low disk space on worker-2: 512 MB free', 'health.disk', 'rollbar-message', 'info', 'muted', 820, 0, 14],
            ['Deprecated: strftime() is deprecated', 'App\\Support\\Dates::legacy', 'message-only', 'debug', 'muted', 5032, 0, 14],
            ['Illuminate\\Validation\\ValidationException: The email field must be a valid email address.', 'POST /newsletter', 'pii-scrubbed', 'info', 'resolved', 77, 70, 7],
            ['RedisException: read error on connection to 10.0.0.12:6379', 'Illuminate\\Redis\\Connections\\PhpRedisConnection::command', 'php-laravel-queue-job', 'fatal', 'unresolved', 6, 0, 5],
        ],
        'Checkout web' => [
            ["TypeError: Cannot read properties of undefined (reading 'total')", 'app/checkout.js in Checkout.pay', 'js-browser-breadcrumbs', 'error', 'unresolved', 731, 402, 9],
            ['UnhandledRejection: Request failed with status code 502', 'src/api/client.ts in request', 'node-unhandled-rejection', 'error', 'unresolved', 158, 97, 3],
            ['ChunkLoadError: Loading chunk 412 failed.', 'webpack/runtime in jsonp', 'js-browser-breadcrumbs', 'warning', 'unresolved', 2290, 1544, 12],
            ['ReferenceError: dataLayer is not defined', 'src/analytics.ts in track', 'rollbar-js-trace-telemetry', 'error', 'unresolved', 45, 39, 2],
            ['RefundError: The refund is larger than the payment.', 'shop.refunds in issue_refund', 'python-chained-exception', 'error', 'unresolved', 21, 6, 6],
            ['KeyError: \'currency\'', 'shop.prices in convert', 'rollbar-trace-chain', 'error', 'unresolved', 88, 33, 4],
            ['SecurityError: Failed to read the \'localStorage\' property from \'Window\'', 'src/store/cart.ts in load', 'js-browser-breadcrumbs', 'warning', 'unresolved', 66, 61, 11],
            ['AbortError: The user aborted a request.', 'src/api/client.ts in request', 'node-unhandled-rejection', 'info', 'muted', 4410, 2210, 13],
            ['Vue warn: Invalid prop: type check failed for prop "amount"', 'src/components/Price.vue', 'rollbar-js-trace-telemetry', 'warning', 'resolved', 312, 140, 10],
            ['Payment widget did not load in 10 seconds', 'checkout.widget', 'rollbar-message', 'warning', 'unresolved', 19, 17, 1],
            ['NetworkError when attempting to fetch resource.', 'src/api/client.ts in request', 'js-browser-breadcrumbs', 'error', 'resolved', 140, 120, 9],
            ['RangeError: Maximum call stack size exceeded', 'src/utils/deepClone.ts in clone', 'js-browser-breadcrumbs', 'fatal', 'unresolved', 3, 2, 0],
            ['TypeError: Failed to fetch dynamically imported module', 'src/router.ts in lazy', 'rollbar-js-trace-telemetry', 'error', 'unresolved', 52, 48, 5],
            ['ValueError: invalid literal for int() with base 10: \'abc\'', 'shop.orders in parse_quantity', 'rollbar-trace-chain', 'error', 'resolved', 14, 5, 8],
        ],
    ];

    /**
     * @return array{organization: Organization, owner: User, projects: int, issues: int, events: int}
     */
    public static function seed(string $email, string $password): array
    {
        return DB::transaction(function () use ($email, $password): array {
            $now = CarbonImmutable::now('UTC')->startOfMinute();

            $owner = User::query()->firstOrCreate(['email' => $email], ['name' => 'Ana Example', 'password' => $password]);
            $owner->forceFill(['email_verified_at' => $owner->email_verified_at ?? $now])->save();

            $organization = Organization::query()->create(['name' => 'Example Inc', 'slug' => self::ORGANIZATION_SLUG]);
            $organization->users()->attach($owner->id, ['role' => Organization::ROLE_OWNER]);

            $team = [];

            foreach ([['Ben Example', 'ben@example.com', 'admin'], ['Cleo Example', 'cleo@example.com', 'member']] as [$name, $address, $role]) {
                $user = User::query()->firstOrCreate(['email' => $address], ['name' => $name, 'password' => Str::random(32)]);
                $user->forceFill(['email_verified_at' => $user->email_verified_at ?? $now])->save();
                $organization->users()->syncWithoutDetaching([$user->id => ['role' => $role]]);
                $team[] = $user;
            }

            $assignees = [$owner, ...$team];

            OrganizationInvitation::query()->create([
                'organization_id' => $organization->id,
                'email' => 'dev@example.com',
                'role' => Organization::ROLE_MEMBER,
                'token_hash' => OrganizationInvitation::hashToken(Str::random(48)),
                'invited_by_user_id' => $owner->id,
                'expires_at' => $now->addDays(5),
            ]);

            $email = NotificationChannel::query()->create(['organization_id' => $organization->id, 'type' => 'email', 'name' => 'On-call email', 'config' => ['address' => 'oncall@example.com']]);
            $slack = NotificationChannel::query()->create(['organization_id' => $organization->id, 'type' => 'slack', 'name' => '#errors on Slack', 'config' => ['url' => 'https://hooks.slack.com/services/T0000/B0000/example']]);
            $webhook = NotificationChannel::query()->create(['organization_id' => $organization->id, 'type' => 'webhook', 'name' => 'Incident bot', 'config' => ['url' => 'https://hooks.example.com/rustybar', 'secret' => 'whsec_'.Str::random(40)]]);

            $totals = ['projects' => 0, 'issues' => 0, 'events' => 0];
            $platforms = ['Storefront' => 'laravel', 'Checkout web' => 'vue'];

            foreach (self::ISSUES as $projectName => $issues) {
                $project = $organization->projects()->create([
                    'name' => $projectName,
                    'slug' => Project::uniqueSlug($organization->id, $projectName),
                    'platform' => $platforms[$projectName],
                ]);
                $project->keys()->create(['name' => 'Default', 'kind' => ProjectKey::KIND_SENTRY, 'public_key' => ProjectKey::newPublicKey()]);
                $project->keys()->create(['name' => 'Server token', 'kind' => ProjectKey::KIND_ROLLBAR, 'public_key' => ProjectKey::newPublicKey(), 'scope' => ProjectKey::SCOPE_POST_SERVER_ITEM]);
                $project->keys()->create(['name' => 'Browser token', 'kind' => ProjectKey::KIND_ROLLBAR, 'public_key' => ProjectKey::newPublicKey(), 'scope' => ProjectKey::SCOPE_POST_CLIENT_ITEM, 'rate_limit_per_minute' => 600]);

                foreach (self::RELEASES as $index => $version) {
                    $project->releases()->create(['version' => $version])->forceFill(['created_at' => $now->subDays(14 - $index * 4)])->save();
                }

                foreach (['production', 'staging'] as $name) {
                    $project->environments()->forceCreate(['name' => $name, 'is_hidden' => false]);
                }

                $rule = AlertRule::query()->create(['project_id' => $project->id, 'name' => 'New issues in production', 'trigger' => SignalKind::NewIssue, 'environment' => 'production', 'cooldown_minutes' => 60]);
                $rule->channels()->sync([$email->id, $slack->id]);
                $rule = AlertRule::query()->create(['project_id' => $project->id, 'name' => 'Regressions', 'trigger' => SignalKind::Regression, 'cooldown_minutes' => 60]);
                $rule->channels()->sync([$slack->id, $webhook->id]);
                $rule = AlertRule::query()->create(['project_id' => $project->id, 'name' => 'Spikes', 'trigger' => SignalKind::Threshold, 'threshold_count' => 500, 'threshold_window_minutes' => 60, 'min_level' => Level::Error, 'cooldown_minutes' => 120]);
                $rule->channels()->sync([$webhook->id]);

                foreach ($issues as $index => $definition) {
                    $totals['events'] += self::issue($project, $definition, $index, $now, $assignees);
                    $totals['issues']++;
                }

                $totals['projects']++;
            }

            return ['organization' => $organization, 'owner' => $owner] + $totals;
        });
    }

    /**
     * @param  array{0: string, 1: string, 2: string, 3: string, 4: string, 5: int, 6: int, 7: int}  $definition
     * @param  list<User>  $assignees
     */
    private static function issue(Project $project, array $definition, int $index, CarbonImmutable $now, array $assignees): int
    {
        [$title, $culprit, $fixture, $level, $status, $timesSeen, $usersSeen, $firstDaysAgo] = $definition;

        $firstSeen = $now->subDays($firstDaysAgo)->subHours(($index * 7) % 23)->subMinutes(($index * 13) % 59);
        $lastSeen = $status === 'resolved' ? $firstSeen->addDays(max(0, intdiv($firstDaysAgo, 2))) : $now->subMinutes(3 + $index * 11 % 300);
        $lastSeen = $lastSeen->lessThan($firstSeen) ? $firstSeen : $lastSeen;
        $firstRelease = self::RELEASES[min(3, intdiv(14 - $firstDaysAgo, 4))];
        $regression = $status === 'unresolved' && in_array($index, [1, 4], true);

        $issue = new Issue;
        $issue->forceFill([
            'project_id' => $project->id,
            'fingerprint' => hash('sha256', $project->id.'|'.$title),
            'secondary_hash' => hash('sha256', $culprit),
            'grouping_version' => 1,
            'title' => $title,
            'culprit' => $culprit,
            'level' => $level,
            'platform' => $project->platform === 'vue' ? 'javascript' : 'php',
            'status' => $status,
            'is_regression' => $regression,
            'regressed_at' => $regression ? $now->subHours(5 + $index) : null,
            'resolved_at' => $status === 'resolved' ? $lastSeen->addHour() : null,
            'resolved_in_release' => $status === 'resolved' && $index % 2 === 0 ? '2026.12.1' : null,
            'muted_until' => $status === 'muted' && $index % 2 === 0 ? $now->addDays(3) : null,
            'assigned_user_id' => $index % 3 === 0 ? $assignees[intdiv($index, 3) % count($assignees)]->id : null,
            'first_seen' => $firstSeen,
            'last_seen' => $lastSeen,
            'times_seen' => $timesSeen,
            'users_seen' => $usersSeen,
            'first_release' => $firstRelease,
            'last_release' => $status === 'resolved' ? $firstRelease : self::RELEASES[3],
            'created_at' => $firstSeen,
            'updated_at' => $lastSeen,
        ])->save();

        // The hourly counts spread the events between the first and the last
        // time, with more events near the end.
        $hours = max(1, (int) $firstSeen->diffInHours($lastSeen));
        $buckets = [];

        for ($n = 0; $n < $timesSeen; $n++) {
            $offset = (int) floor($hours * (1 - (mt_rand() / mt_getrandmax()) ** 2.2));
            $hour = $firstSeen->addHours(min($hours, $offset))->startOfHour()->format('Y-m-d H:i:s');
            $buckets[$hour] = ($buckets[$hour] ?? 0) + 1;
        }

        foreach (array_chunk(array_map(fn (string $hour, int $count): array => [
            'issue_id' => $issue->id, 'project_id' => $project->id, 'hour' => $hour, 'count' => $count,
        ], array_keys($buckets), array_values($buckets)), 500) as $rows) {
            DB::table('issue_hourly_counts')->insert($rows);
        }

        // The stored events: at most 12 for each issue, the newest one at
        // last_seen.
        $template = json_decode((string) file_get_contents(base_path("tests/fixtures/events/{$fixture}.json")), true, flags: JSON_THROW_ON_ERROR);
        $stored = min(12, $timesSeen);
        $span = max(1, (int) $firstSeen->diffInMinutes($lastSeen));
        $pairs = ['environment' => [], 'release' => [$issue->first_release => true, $issue->last_release => true]];

        for ($n = 0; $n < $stored; $n++) {
            $time = $n === $stored - 1 ? $lastSeen : $firstSeen->addMinutes((int) ($span * ($n / max(1, $stored - 1))));
            $environment = $n % 4 === 3 ? 'staging' : 'production';
            $release = self::RELEASES[min(3, max(0, 3 - intdiv((int) $time->diffInDays($now), 4)))];
            $eventId = (string) Str::uuid();
            $payload = self::payload($template, $title, $level, $eventId, $time, $environment, $release, $n);

            $event = new Event;
            $event->forceFill([
                'project_id' => $project->id,
                'issue_id' => $issue->id,
                'event_id' => $eventId,
                'received_at' => $time,
                'occurred_at' => $time,
                'environment' => $environment,
                'release' => $release,
                'level' => $level,
                'platform' => $payload['platform'],
                'user_id' => $payload['user']['id'] ?? null,
                'payload' => $payload,
            ])->save();

            $pairs['environment'][$environment] = true;
            $pairs['release'][$release] = true;
            $tags = ($payload['tags'] ?? []) + ['environment' => $environment, 'release' => $release, 'server_name' => $payload['server_name'] ?? 'web-'.($n % 3 + 1)];

            foreach ($tags as $key => $value) {
                DB::table('event_tags')->insert(['event_id' => $event->id, 'project_id' => $project->id, 'issue_id' => $issue->id, 'key' => $key, 'value' => (string) $value]);
            }
        }

        // The pairs of the issue filters, as the Rust ingest writes them.
        foreach (['environment' => 'issue_environments', 'release' => 'issue_releases'] as $column => $table) {
            DB::table($table)->insert(array_map(fn (string $value): array => [
                'project_id' => $project->id, 'issue_id' => $issue->id, $column => $value,
            ], array_keys($pairs[$column])));
        }

        self::activity($issue, $status, $assignees, $lastSeen, $index);

        return $stored;
    }

    /**
     * @param  array<string, mixed>  $template
     * @return array<string, mixed>
     */
    private static function payload(array $template, string $title, string $level, string $eventId, CarbonImmutable $time, string $environment, string $release, int $n): array
    {
        $payload = $template;
        $payload['event_id'] = $eventId;
        $payload['timestamp'] = $time->format('Y-m-d\TH:i:s.u\Z');
        $payload['received_at'] = $time->addMilliseconds(120)->format('Y-m-d\TH:i:s.u\Z');
        $payload['environment'] = $environment;
        $payload['release'] = $release;
        $payload['level'] = $level;

        [$type, $value] = str_contains($title, ': ') ? explode(': ', $title, 2) : [null, $title];

        if (isset($payload['exception']['values']) && $type !== null) {
            $last = count($payload['exception']['values']) - 1;
            $payload['exception']['values'][$last]['type'] = $type;
            $payload['exception']['values'][$last]['value'] = $value;
        } elseif (isset($payload['message'])) {
            $payload['message'] = ['formatted' => $title];
        }

        if (isset($payload['user']['id'])) {
            $payload['user']['id'] = (string) (40 + $n % 7);
        }

        if (isset($payload['breadcrumbs'])) {
            foreach ($payload['breadcrumbs'] as $i => $breadcrumb) {
                $payload['breadcrumbs'][$i]['timestamp'] = $time->subMilliseconds((count($payload['breadcrumbs']) - $i) * 850)->format('Y-m-d\TH:i:s.u\Z');
            }
        }

        return $payload;
    }

    /**
     * @param  list<User>  $users
     */
    private static function activity(Issue $issue, string $status, array $users, CarbonImmutable $lastSeen, int $index): void
    {
        $at = fn (int $hours): CarbonImmutable => $lastSeen->subHours($hours)->lessThan($issue->first_seen) ? $issue->first_seen : $lastSeen->subHours($hours);

        if ($issue->assigned_user_id !== null) {
            $assignee = collect($users)->firstWhere('id', $issue->assigned_user_id);
            IssueActivity::query()->create(['issue_id' => $issue->id, 'user_id' => $users[0]->id, 'type' => 'assigned', 'data' => ['assignee_id' => $assignee->id, 'assignee_name' => $assignee->name]])
                ->forceFill(['created_at' => $at(20)])->save();
        }

        if ($index % 4 === 0) {
            IssueComment::query()->create(['issue_id' => $issue->id, 'user_id' => $users[$index % count($users)]->id, 'body' => 'The job retries three times. Check the queue worker logs on worker-1.'])
                ->forceFill(['created_at' => $at(6)])->save();
        }

        $type = match ($status) {
            'resolved' => $issue->resolved_in_release === null ? 'resolved' : 'resolved_in_release',
            'muted' => 'muted',
            default => null,
        };

        if ($type !== null) {
            IssueActivity::query()->create([
                'issue_id' => $issue->id,
                'user_id' => $users[1]->id,
                'type' => $type,
                'data' => match ($type) {
                    'resolved_in_release' => ['release' => $issue->resolved_in_release],
                    'muted' => $issue->muted_until === null ? null : ['until' => IssueDetail::time($issue->muted_until)],
                    default => null,
                },
            ])->forceFill(['created_at' => $status === 'resolved' ? $issue->resolved_at : $at(2)])->save();
        }

        if ($issue->is_regression) {
            IssueActivity::query()->create(['issue_id' => $issue->id, 'user_id' => null, 'type' => 'regression', 'data' => ['release' => $issue->last_release]])
                ->forceFill(['created_at' => $issue->regressed_at])->save();
        }
    }
}
