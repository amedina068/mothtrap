<?php

namespace App\Http\Controllers\Projects;

use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Project;
use App\Models\ProjectKey;
use App\Support\IssueDetail;
use App\Support\SdkSnippets;
use Carbon\CarbonImmutable;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;
use Inertia\Inertia;
use Inertia\Response;

/**
 * The first-run page of a project. It shows the DSN, the Rollbar browser
 * token, the SDK snippets and a test command. The page polls the firstEvent
 * prop and shows "First event received" when the first event exists.
 *
 * The page never holds the Rollbar server token, not even a masked value.
 * The server snippets show a placeholder. The Keys page shows a new server
 * token one time, after the create or rotate action. A
 * project without a browser token gets a placeholder and a "Create browser
 * token" button that posts to the guarded `projects.keys.store` action.
 */
class FirstEventController extends Controller
{
    use AuthorizesProjects;

    private const SERVER_TOKEN_PLACEHOLDER = '<post_server_item token>';

    private const CLIENT_TOKEN_PLACEHOLDER = '<post_client_item token>';

    public function __invoke(Request $request, Project $project): Response
    {
        $this->ensureCanView($request, $project);

        return Inertia::render('projects/FirstEvent', [
            'project' => fn (): array => ['id' => $project->id, 'name' => $project->name],
            'connection' => fn (): array => $this->connection($project),
            'client_token' => fn (): ?string => $this->clientToken($project),
            'can' => fn (): array => ['manageKeys' => Gate::allows('manageKeys', $project)],
            'snippets' => fn (): array => SdkSnippets::render($this->snippetValues($project)),
            'firstEvent' => fn (): ?array => $this->firstEvent($project),
        ]);
    }

    /**
     * @return array<string, string>
     */
    private function snippetValues(Project $project): array
    {
        $connection = $this->connection($project);
        $dsn = (string) $connection['dsn'];
        $appUrl = rtrim((string) config('app.url'), '/');

        return [
            'DSN' => $dsn,
            'SENTRY_KEY' => (string) parse_url($dsn, PHP_URL_USER),
            'ENVELOPE_URL' => "{$appUrl}/api/{$project->id}/envelope/",
            'ROLLBAR_TOKEN' => self::SERVER_TOKEN_PLACEHOLDER,
            'ROLLBAR_CLIENT_TOKEN' => $this->clientToken($project) ?? self::CLIENT_TOKEN_PLACEHOLDER,
            'ROLLBAR_ENDPOINT' => $connection['rollbar']['endpoint'],
            'ROLLBAR_ITEM_URL' => $connection['rollbar']['item_url'],
        ];
    }

    /**
     * The DSN and the Rollbar URLs. The server token is not in the list.
     *
     * @return array{dsn: string|null, rollbar: array{endpoint: string, item_url: string}}
     */
    private function connection(Project $project): array
    {
        return [
            'dsn' => $project->connectionDetails()['dsn'],
            'rollbar' => Project::rollbarUrls(),
        ];
    }

    /**
     * The oldest active post_client_item token of the project, or null.
     */
    private function clientToken(Project $project): ?string
    {
        $token = $project->keys()
            ->where('kind', ProjectKey::KIND_ROLLBAR)
            ->where('scope', ProjectKey::SCOPE_POST_CLIENT_ITEM)
            ->where('is_active', true)
            ->orderBy('id')
            ->value('public_key');

        return is_string($token) ? $token : null;
    }

    /**
     * The oldest event of the project, or null. The query uses the
     * (project_id, received_at) index of the events table. The database
     * stores UTC text with no zone, so received_at is parsed as UTC.
     *
     * @return array{issue_id: int, issue_url: string, title: string|null, received_at: string}|null
     */
    private function firstEvent(Project $project): ?array
    {
        $event = DB::table('events')
            ->where('project_id', $project->id)
            ->orderBy('received_at')
            ->orderBy('id')
            ->first(['issue_id', 'received_at']);

        if ($event === null) {
            return null;
        }

        $title = DB::table('issues')->where('id', $event->issue_id)->value('title');

        return [
            'issue_id' => (int) $event->issue_id,
            'issue_url' => route('projects.issues.show', [$project, (int) $event->issue_id]),
            'title' => is_string($title) ? $title : null,
            'received_at' => IssueDetail::time(CarbonImmutable::parse((string) $event->received_at, 'UTC')),
        ];
    }
}
