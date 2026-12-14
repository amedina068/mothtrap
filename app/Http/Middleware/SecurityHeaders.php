<?php

namespace App\Http\Middleware;

use Closure;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Vite;
use Symfony\Component\HttpFoundation\Response;

/**
 * The security headers of the web pages.
 *
 * The CSP allows the scripts of the app origin and the inline scripts with
 * the nonce of the request. `@vite` and the inline script of app.blade.php
 * use that nonce. The inline styles stay allowed, because Vue sets style
 * attributes. HSTS goes only on an HTTPS response. A response to a signed-in
 * user is not stored in the browser cache, so Back after log out does not
 * show it.
 */
class SecurityHeaders
{
    public const HSTS = 'max-age=31536000';

    /**
     * @param  Closure(Request): Response  $next
     */
    public function handle(Request $request, Closure $next): Response
    {
        $nonce = Vite::useCspNonce();

        $response = $next($request);

        $response->headers->set('X-Frame-Options', 'DENY');
        $response->headers->set('X-Content-Type-Options', 'nosniff');
        $response->headers->set('Referrer-Policy', 'strict-origin-when-cross-origin');
        $response->headers->set('Content-Security-Policy', $this->policy($nonce));

        if ($request->isSecure()) {
            $response->headers->set('Strict-Transport-Security', self::HSTS);
        }

        if ($request->user() !== null) {
            $response->headers->set('Cache-Control', 'no-store, private');
        }

        return $response;
    }

    private function policy(string $nonce): string
    {
        $self = $this->origins();
        $dev = $this->devServer();
        $devSocket = $dev === null ? null : (string) preg_replace('#^http#', 'ws', $dev);

        $directives = [
            'default-src' => ["'self'"],
            'script-src' => ["'self'", "'nonce-{$nonce}'", ...$self, $dev],
            'style-src' => ["'self'", "'unsafe-inline'", ...$self, $dev],
            'img-src' => ["'self'", 'data:', 'blob:', ...$self, $dev],
            'font-src' => ["'self'", 'data:', ...$self, $dev],
            'connect-src' => ["'self'", ...$self, $dev, $devSocket],
            'object-src' => ["'none'"],
            'base-uri' => ["'self'"],
            'form-action' => ["'self'", ...$self],
            'frame-ancestors' => ["'none'"],
        ];

        return implode('; ', array_map(
            fn (string $name, array $sources): string => $name.' '.implode(' ', array_unique(array_filter($sources))),
            array_keys($directives),
            $directives,
        ));
    }

    /**
     * The origin of APP_URL. The asset URLs use it, and a visitor can open
     * the app on another trusted host name.
     *
     * @return list<string>
     */
    private function origins(): array
    {
        $parts = parse_url((string) config('app.url'));

        if (! isset($parts['scheme'], $parts['host'])) {
            return [];
        }

        return [$parts['scheme'].'://'.$parts['host'].(isset($parts['port']) ? ':'.$parts['port'] : '')];
    }

    /**
     * The Vite dev server (`npm run dev`), or null for the built assets.
     */
    private function devServer(): ?string
    {
        if (! Vite::isRunningHot()) {
            return null;
        }

        $url = trim((string) @file_get_contents(Vite::hotFile()));

        return preg_match('#^https?://[^/\s]+#', $url, $match) ? $match[0] : null;
    }
}
