<?php

namespace App\Http\Middleware;

use App\Alerts\Senders\EmailSender;
use App\Models\Project;
use App\Models\User;
use App\Support\CurrentOrganization;
use Closure;
use Illuminate\Http\Request;
use Inertia\Inertia;
use Inertia\Middleware;
use Symfony\Component\HttpFoundation\Response;

class HandleInertiaRequests extends Middleware
{
    /**
     * The root template that's loaded on the first page visit.
     *
     * @see https://inertiajs.com/server-side-setup#root-template
     *
     * @var string
     */
    protected $rootView = 'app';

    /**
     * Encrypt the browser history when the browser can do it, so Back after
     * log out cannot show the props of a signed-in page.
     */
    public function handle(Request $request, Closure $next): Response
    {
        Inertia::encryptHistory($this->isSecureContext($request));

        return parent::handle($request, $next);
    }

    /**
     * The browser has crypto.subtle only in a secure context: HTTPS, or
     * localhost over HTTP. A plain HTTP address on the LAN has none.
     */
    private function isSecureContext(Request $request): bool
    {
        $host = $request->getHost();

        return $request->isSecure()
            || in_array($host, ['localhost', '127.0.0.1', '[::1]'], true)
            || str_ends_with($host, '.localhost');
    }

    /**
     * Determines the current asset version.
     *
     * @see https://inertiajs.com/asset-versioning
     */
    public function version(Request $request): ?string
    {
        return parent::version($request);
    }

    /**
     * Define the props that are shared by default.
     *
     * @see https://inertiajs.com/shared-data
     *
     * @return array<string, mixed>
     */
    public function share(Request $request): array
    {
        return [
            ...parent::share($request),
            'name' => config('app.name'),
            'auth' => [
                'user' => $this->user($request->user()),
            ],
            'sidebarOpen' => ! $request->hasCookie('sidebar_state') || $request->cookie('sidebar_state') === 'true',
            'workspace' => fn (): ?array => $this->workspace($request),
            'mail_health' => fn (): ?string => $request->user() === null ? null : app(EmailSender::class)->health(),
        ];
    }

    /**
     * The fields of the logged-in user that each page can read. A list of
     * fields, not the model, so a new column never reaches a page.
     *
     * @return array{id: int, name: string, email: string, two_factor_enabled: bool}|null
     */
    private function user(?User $user): ?array
    {
        if ($user === null) {
            return null;
        }

        return [
            'id' => $user->id,
            'name' => $user->name,
            'email' => $user->email,
            'two_factor_enabled' => $user->hasEnabledTwoFactorAuthentication(),
        ];
    }

    /**
     * The organization, its projects and the current project, for the
     * sidebar and the project switcher.
     *
     * @return array{organization: array{id: int, name: string, role: string|null}, projects: list<array{id: int, name: string, platform: string|null}>, project: array{id: int, name: string, platform: string|null}|null}|null
     */
    private function workspace(Request $request): ?array
    {
        $organization = CurrentOrganization::for($request->user());

        if ($organization === null) {
            return null;
        }

        $current = $request->route('project');
        $current = $current instanceof Project && $current->organization_id === $organization->id ? $current : null;

        return [
            'organization' => [
                'id' => $organization->id,
                'name' => $organization->name,
                'role' => $organization->getRelationValue('pivot')?->getAttribute('role'),
            ],
            'projects' => $organization->projects()
                ->orderBy('name')
                ->get(['id', 'name', 'platform'])
                ->map(fn (Project $project): array => ['id' => $project->id, 'name' => $project->name, 'platform' => $project->platform])
                ->all(),
            'project' => $current === null ? null : ['id' => $current->id, 'name' => $current->name, 'platform' => $current->platform],
        ];
    }
}
