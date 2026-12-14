<?php

namespace App\Http\Controllers;

use App\Models\OrganizationInvitation;
use App\Models\User;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\Rules\Password;
use Illuminate\Validation\ValidationException;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The invitation link. A new person sets a name and a password. A person
 * with an account logs in, and then joins with one click. The page posts
 * to its own URL, so no page prop holds the token.
 */
class InvitationController extends Controller
{
    public function show(Request $request, string $token): Response
    {
        // The URL holds the token. Keep the page out of the plain history state.
        Inertia::encryptHistory();

        $invitation = OrganizationInvitation::findByToken($token);

        if ($invitation === null || ! $invitation->isPending()) {
            return Inertia::render('auth/AcceptInvitation', ['invitation' => null]);
        }

        $user = $request->user();
        $existing = User::query()->where('email', $invitation->email)->exists();

        return Inertia::render('auth/AcceptInvitation', [
            'invitation' => [
                'email' => $invitation->email,
                'role' => $invitation->role,
                'organization' => $invitation->organization->name,
                'expires_at' => $invitation->expires_at->copy()->utc()->format('Y-m-d\TH:i:s\Z'),
            ],
            // new: make an account. login: log in first. join: the logged-in
            // user is the invited person. other: another user is logged in.
            'mode' => match (true) {
                $user !== null && strcasecmp($user->email, $invitation->email) === 0 => 'join',
                $user !== null => 'other',
                $existing => 'login',
                default => 'new',
            },
        ]);
    }

    public function accept(Request $request, string $token): RedirectResponse
    {
        $invitation = OrganizationInvitation::findByToken($token);

        if ($invitation === null || ! $invitation->isPending()) {
            throw ValidationException::withMessages(['token' => 'This invitation is not valid. Ask an admin for a new link.']);
        }

        $user = $request->user();

        if ($user !== null && strcasecmp($user->email, $invitation->email) !== 0) {
            throw ValidationException::withMessages(['token' => 'This invitation is for another email address. Log out, then open the link again.']);
        }

        $input = [];

        if ($user === null) {
            if (User::query()->where('email', $invitation->email)->exists()) {
                return redirect()->guest(route('login'));
            }

            $input = $request->validate([
                'name' => ['required', 'string', 'max:255'],
                'password' => ['required', 'string', Password::default(), 'confirmed'],
            ]);
        }

        // Two requests with one link at the same time: the row lock makes the
        // second request wait, and then it sees the link as used.
        $user = DB::transaction(function () use ($invitation, $user, $input): User {
            $locked = OrganizationInvitation::query()->whereKey($invitation->id)->lockForUpdate()->first();

            if ($locked === null || ! $locked->isPending()) {
                throw ValidationException::withMessages(['token' => 'This invitation is not valid. Ask an admin for a new link.']);
            }

            if ($user === null) {
                $user = User::query()->create([
                    'name' => trim($input['name']),
                    'email' => $locked->email,
                    'password' => $input['password'],
                ]);
                $user->forceFill(['email_verified_at' => now()])->save();
            }

            $locked->organization->users()->syncWithoutDetaching([$user->id => ['role' => $locked->role]]);
            $locked->forceFill(['accepted_at' => now()])->save();

            return $user;
        });

        if ($request->user() === null) {
            Auth::login($user);
            $request->session()->regenerate();
        }

        Inertia::flash('toast', ['type' => 'success', 'message' => "You joined {$invitation->organization->name}."]);

        return redirect()->route('projects.index');
    }
}
