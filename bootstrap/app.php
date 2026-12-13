<?php

use App\Http\Middleware\HandleAppearance;
use App\Http\Middleware\HandleInertiaRequests;
use App\Http\Middleware\RedirectToSetup;
use App\Http\Middleware\SecurityHeaders;
use App\Http\Middleware\TrustHosts;
use App\Http\Middleware\TrustProxies;
use App\Http\Middleware\UseAppUrl;
use Illuminate\Auth\AuthenticationException;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Configuration\Exceptions;
use Illuminate\Foundation\Configuration\Middleware;
use Illuminate\Http\Middleware\AddLinkHeadersForPreloadedAssets;
use Illuminate\Http\Request;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;

return Application::configure(basePath: dirname(__DIR__))
    ->withRouting(
        web: __DIR__.'/../routes/web.php',
        api: __DIR__.'/../routes/api.php',
        commands: __DIR__.'/../routes/console.php',
        health: '/up',
    )
    ->withMiddleware(function (Middleware $middleware): void {
        $middleware->encryptCookies(except: ['appearance', 'sidebar_state']);

        // Trust the bundled Caddy (and TRUSTED_PROXIES), answer only for the
        // host of APP_URL, and build each URL from APP_URL. See
        // config/rustybar.php.
        $middleware->replace(Illuminate\Http\Middleware\TrustProxies::class, TrustProxies::class);
        $middleware->append(TrustHosts::class);
        $middleware->append(UseAppUrl::class);

        $middleware->web(append: [
            HandleAppearance::class,
            HandleInertiaRequests::class,
            AddLinkHeadersForPreloadedAssets::class,
            RedirectToSetup::class,
        ]);

        // First in the group, so an error page (for example a 404 from the
        // route binding) also gets the headers.
        $middleware->web(prepend: [SecurityHeaders::class]);
    })
    ->withExceptions(function (Exceptions $exceptions): void {
        $rendersJson = fn (Request $request): bool => $request->is('api/*') || $request->expectsJson();

        $exceptions->shouldRenderJsonWhen($rendersJson);

        // A guest request from an open page (an Inertia visit or a form post)
        // comes from a session that ended. Tell the user on the login page.
        // A plain visit of a URL by a guest gets no notice.
        $exceptions->render(function (AuthenticationException $exception, Request $request) use ($rendersJson) {
            $loginUrl = $exception->redirectTo($request);

            if ($loginUrl === null || $rendersJson($request) || (! $request->inertia() && $request->isMethod('GET'))) {
                return null;
            }

            return redirect()->guest($loginUrl)->with('status', __('Your session ended. Log in again.'));
        });

        // One JSON body for each 404. A record of another organization and a
        // missing record give the same answer, and the answer never names a
        // model class. Route model binding arrives here as a 404 too. The
        // HTML 404 page does not change.
        $exceptions->render(function (NotFoundHttpException $exception, Request $request) use ($rendersJson) {
            return $rendersJson($request) ? response()->json(['message' => __('We cannot find this page.')], 404) : null;
        });
    })->create();
