<?php

namespace App\Http\Controllers;

use App\Models\User;
use App\Support\Instance\LoginLink;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Laravel\Fortify\Events\TwoFactorAuthenticationChallenged;

/**
 * Logs in with a one-time link from `rustybar:install` or `rustybar:demo`.
 *
 * The link has a relative signature and a nonce that works one time. A link
 * that is not valid sends the person to the login page with a message.
 *
 * The link replaces the password, not the two-factor code. If the user has
 * two-factor authentication on, the link starts the Fortify challenge with the
 * same session state as a password login, and logs in nobody.
 */
class LoginLinkController extends Controller
{
    public function __invoke(Request $request, int $user, string $nonce): RedirectResponse
    {
        if (! $request->hasValidSignature(absolute: false)) {
            return $this->refuse();
        }

        $account = LoginLink::consume($user, $nonce);

        if (! $account instanceof User) {
            return $this->refuse();
        }

        if ($account->hasEnabledTwoFactorAuthentication()) {
            return $this->challenge($request, $account);
        }

        Auth::login($account);
        $request->session()->regenerate();

        return redirect(config('fortify.home'));
    }

    private function challenge(Request $request, User $account): RedirectResponse
    {
        $request->session()->regenerate();
        $request->session()->put([
            'login.id' => $account->getKey(),
            'login.remember' => false,
        ]);

        TwoFactorAuthenticationChallenged::dispatch($account);

        return redirect()->route('two-factor.login');
    }

    private function refuse(): RedirectResponse
    {
        return redirect('/login')->withErrors([
            'email' => 'This login link expired or was used. Run php artisan rustybar:install --json on the server to get a new link.',
        ]);
    }
}
