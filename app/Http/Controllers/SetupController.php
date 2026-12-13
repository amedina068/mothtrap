<?php

namespace App\Http\Controllers;

use App\Actions\Instance\CreateInstanceOwner;
use App\Models\Project;
use App\Support\InstanceSetup;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Validation\ValidationException;
use Inertia\Inertia;
use Symfony\Component\HttpFoundation\Response;

/**
 * The first-run page of a self-hosted instance. It creates the owner account,
 * the organization and the first project. Then it sends the owner to the
 * first-event page of that project.
 *
 * The page shows the form only for the correct setup token. Without the token,
 * it tells the operator where to find the setup URL. After the first user
 * exists, GET sends the visitor to the login page and POST returns 404.
 */
class SetupController extends Controller
{
    /**
     * The commands that print the setup URL, one for each type of install.
     */
    private const SETUP_URL_COMMANDS = [
        ['label' => 'Docker', 'command' => 'docker logs rustybar'],
        ['label' => 'Docker Compose', 'command' => 'docker compose logs web'],
        ['label' => 'Any install', 'command' => 'php artisan rustybar:setup-url'],
    ];

    private const SESSION_TOKEN = 'setup_token';

    private const SESSION_TOKEN_WRONG = 'setup_token_wrong';

    public function show(Request $request): Response
    {
        $response = $this->showPage($request);

        // A browser or a proxy must not keep a copy of a setup page.
        $response->headers->set('Cache-Control', 'no-store, private');

        return $response;
    }

    private function showPage(Request $request): Response
    {
        if (! InstanceSetup::isNeeded()) {
            return redirect('/login')->with('status', 'This instance is already set up. Log in with your account.');
        }

        // The setup URL brings the token. Keep it in the session and send the
        // browser to /setup, so the token is not in the address bar, the
        // history or the Referer of a later request.
        if ($request->query->has('token')) {
            $token = $this->tokenFrom($request->query('token'));

            // Each visit with a token value replaces the stored token.
            if ($token !== '') {
                $request->session()->forget(self::SESSION_TOKEN);
            }

            if (InstanceSetup::tokenMatches($token)) {
                $request->session()->put(self::SESSION_TOKEN, $token);
            } elseif ($token !== '') {
                $request->session()->flash(self::SESSION_TOKEN_WRONG, true);
            }

            return redirect()->route('setup.show');
        }

        $token = (string) $request->session()->get(self::SESSION_TOKEN, '');
        $tokenIsValid = InstanceSetup::tokenMatches($token);

        // The token stays on the server. The page only knows if it is valid.
        return Inertia::render('auth/Setup', [
            'tokenIsValid' => $tokenIsValid,
            'tokenWasWrong' => (bool) $request->session()->get(self::SESSION_TOKEN_WRONG, false),
            'setupUrlCommands' => self::SETUP_URL_COMMANDS,
            'defaults' => [
                'organization' => CreateInstanceOwner::DEFAULT_ORGANIZATION,
                'project' => CreateInstanceOwner::DEFAULT_PROJECT,
            ],
        ])->toResponse($request);
    }

    public function store(Request $request, CreateInstanceOwner $owners): RedirectResponse
    {
        abort_unless(InstanceSetup::isNeeded(), 404);

        $input = $request->validate([
            'token' => ['nullable', 'string'],
            'name' => ['required', 'string', 'max:255'],
            'email' => ['required', 'string'],
            'password' => ['required', 'string', 'confirmed'],
            'organization' => ['nullable', 'string', 'max:255'],
            'project' => ['nullable', 'string', 'max:255'],
        ]);

        // A token in the body (a script, or an old form) comes first. Else
        // the form uses the token that the setup URL put in the session.
        $token = $input['token'] ?? (string) $request->session()->get(self::SESSION_TOKEN, '');

        if (! InstanceSetup::tokenMatches($token)) {
            throw ValidationException::withMessages([
                'token' => 'The setup token is not correct. Copy the setup URL from the log of the container, or run php artisan rustybar:setup-url.',
            ]);
        }

        $owner = $owners->createFirstOwner([
            'name' => $input['name'],
            'email' => $input['email'],
            'password' => $input['password'],
            'password_confirmation' => (string) $request->input('password_confirmation'),
            'organization' => $input['organization'] ?? null,
            'project' => $input['project'] ?? null,
        ]);

        // Another request created the first account while this one waited.
        abort_if($owner === null, 404);

        Auth::login($owner);
        $request->session()->forget(self::SESSION_TOKEN);
        $request->session()->regenerate();

        // The owner continues on the first-run page of the first project. It
        // shows the DSN and the SDK snippets.
        $project = Project::query()->whereIn('organization_id', $owner->organizations()->select('organizations.id'))->orderBy('id')->first();

        return $project === null
            ? redirect()->route('dashboard')
            : redirect()->route('projects.first-event', $project);
    }

    /**
     * Reads the token from the query. An operator can paste the full setup URL
     * into the token field, so the method also reads the token from a URL.
     */
    private function tokenFrom(mixed $value): string
    {
        $value = is_string($value) ? trim($value) : '';

        if (str_contains($value, 'token=')) {
            parse_str((string) parse_url($value, PHP_URL_QUERY), $query);
            $value = is_string($query['token'] ?? null) ? $query['token'] : '';
        }

        return $value;
    }
}
