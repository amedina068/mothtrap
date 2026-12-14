<?php

namespace App\Providers;

use App\Alerts\ChannelSenders;
use App\Alerts\Senders\DiscordSender;
use App\Alerts\Senders\EmailSender;
use App\Alerts\Senders\SlackSender;
use App\Alerts\Senders\WebhookSender;
use Carbon\CarbonImmutable;
use Dedoc\Scramble\Scramble;
use Dedoc\Scramble\Support\Generator\OpenApi;
use Dedoc\Scramble\Support\Generator\SecurityScheme;
use Illuminate\Cache\RateLimiting\Limit;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Date;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\RateLimiter;
use Illuminate\Support\ServiceProvider;
use Illuminate\Validation\Rules\Password;
use Inertia\Support\Header;

class AppServiceProvider extends ServiceProvider
{
    /**
     * Register any application services.
     */
    public function register(): void
    {
        $this->registerChannelSenders();
    }

    /**
     * The notification channel types. To add a type, add its sender to this
     * list. The order is the order of the buttons on the channel page.
     */
    protected function registerChannelSenders(): void
    {
        $this->app->tag([EmailSender::class, SlackSender::class, DiscordSender::class, WebhookSender::class], 'alerts.senders');
        $this->app->singleton(ChannelSenders::class);
        $this->app->when(ChannelSenders::class)->needs('$senders')->giveTagged('alerts.senders');
    }

    /**
     * Bootstrap any application services.
     */
    public function boot(): void
    {
        $this->configureDefaults();
        $this->configureApi();
        $this->configureFreshIssues();
    }

    /**
     * A partial reload of the issue list that runs the optional `fresh` prop
     * gets 60 requests a minute for each user. The other loads have no
     * limit. The route is behind `auth`, so each request has a user.
     */
    protected function configureFreshIssues(): void
    {
        RateLimiter::for('issues-fresh', fn (Request $request): Limit => self::runsFreshIssues($request)
            ? Limit::perMinute(60)->by('issues-fresh:'.$request->user()?->id)
            : Limit::none());
    }

    /**
     * Inertia runs an optional prop in each partial reload that does not
     * filter it out: no `only` list, or an `only` path at or under the prop,
     * and no `except` path at or above it.
     */
    private static function runsFreshIssues(Request $request): bool
    {
        if (! $request->hasHeader(Header::PARTIAL_COMPONENT)) {
            return false;
        }

        $paths = fn (string $header): array => array_filter(explode(',', (string) $request->header($header, '')));
        $only = $paths(Header::PARTIAL_ONLY);

        return ($only === [] || array_filter($only, fn (string $path): bool => $path === 'fresh' || str_starts_with($path, 'fresh.')) !== [])
            && ! in_array('fresh', $paths(Header::PARTIAL_EXCEPT), true);
    }

    /**
     * The REST API allows 300 requests a minute for each user (the
     * RUSTYBAR_API_RATE_LIMIT setting). The OpenAPI document says that each
     * API route needs a bearer token.
     */
    protected function configureApi(): void
    {
        RateLimiter::for('api', fn (Request $request) => Limit::perMinute(max(1, (int) config('rustybar.api.rate_limit')))
            ->by((string) ($request->user()?->id ?: $request->ip())));

        Scramble::configure()->withDocumentTransformers(
            fn (OpenApi $openApi) => $openApi->secure(SecurityScheme::http('bearer'))
        );
    }

    /**
     * Configure default behaviors for production-ready applications.
     */
    protected function configureDefaults(): void
    {
        Date::use(CarbonImmutable::class);

        DB::prohibitDestructiveCommands(
            app()->isProduction(),
        );

        Password::defaults(fn (): ?Password => app()->isProduction()
            ? Password::min(12)
                ->mixedCase()
                ->letters()
                ->numbers()
                ->symbols()
                ->uncompromised()
            : null,
        );
    }
}
