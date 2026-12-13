<?php

namespace App\Mcp\Tools;

use App\Models\Event;
use App\Models\User;
use App\Support\IssueDetail;
use App\Support\Page;
use App\Support\TokenAbilities;
use Illuminate\Contracts\JsonSchema\JsonSchema;
use Laravel\Mcp\Request;
use Laravel\Mcp\Response;
use Laravel\Mcp\ResponseFactory;
use Laravel\Mcp\Server\Attributes\Description;
use Laravel\Mcp\Server\Attributes\Name;
use Laravel\Mcp\Server\Attributes\Title;
use Laravel\Mcp\Server\Tools\Annotations\IsDestructive;
use Laravel\Mcp\Server\Tools\Annotations\IsIdempotent;
use Laravel\Mcp\Server\Tools\Annotations\IsOpenWorld;
use Laravel\Mcp\Server\Tools\Annotations\IsReadOnly;
use Throwable;

#[Name('list-events')]
#[Title('List events')]
#[Description('Lists the events of one issue, the newest first: event_id, the receive time, the environment, the release, the level, the user id of the app and the error message. Use it to see when, where and for which release the error happens. Call get-event with an event_id for the full stack trace of that event.')]
#[IsReadOnly]
#[IsDestructive(false)]
#[IsIdempotent]
#[IsOpenWorld(false)]
class ListEventsTool extends ProductTool
{
    public function ability(): string
    {
        return TokenAbilities::ISSUES_READ;
    }

    public function handle(Request $request): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request): Response|ResponseFactory {
            $input = $request->validate([
                'issue_id' => ['required', 'integer'],
                'environment' => ['nullable', 'string', 'max:64'],
                'release' => ['nullable', 'string', 'max:200'],
                'per_page' => ['nullable', 'integer'],
                'cursor' => ['nullable', 'string'],
            ]);

            $issue = self::findIssue($user, (int) $input['issue_id']);

            if (! $issue) {
                return self::issueNotFound((int) $input['issue_id']);
            }

            $events = $issue->events()
                ->when($input['environment'] ?? null, fn ($query, string $environment) => $query->where('environment', $environment))
                ->when($input['release'] ?? null, fn ($query, string $release) => $query->where('release', $release))
                ->orderByDesc('received_at')
                ->orderByDesc('id')
                ->simplePaginate(Page::perPage($input['per_page'] ?? null), ['*'], 'page', Page::pageNumber($input['cursor'] ?? null));

            return self::ok(['issue' => ['id' => $issue->id, 'title' => $issue->title, 'times_seen' => $issue->times_seen]]
                + Page::fromSimple($events, $events->getCollection()->map(fn (Event $event): array => [
                    'event_id' => $event->event_id,
                    'received_at' => IssueDetail::time($event->received_at),
                    'occurred_at' => IssueDetail::time($event->occurred_at),
                    'environment' => $event->environment,
                    'release' => $event->release,
                    'level' => $event->level->value,
                    'platform' => $event->platform,
                    'user_id' => $event->user_id,
                    'message' => self::message($event),
                ])->all()));
        });
    }

    /**
     * The message of the exception that the app raised last, or the log
     * message.
     */
    private static function message(Event $event): ?string
    {
        try {
            $payload = (array) $event->payload;
        } catch (Throwable) {
            return null;
        }

        $exceptions = $payload['exception']['values'] ?? [];

        if (is_array($exceptions) && $exceptions !== []) {
            $last = end($exceptions);

            return trim(($last['type'] ?? '').': '.($last['value'] ?? ''), ': ') ?: null;
        }

        return $payload['message']['formatted'] ?? null;
    }

    /**
     * @return array<string, mixed>
     */
    public function schema(JsonSchema $schema): array
    {
        return [
            'issue_id' => $schema->integer()->description('The id from list-issues.')->required(),
            'environment' => $schema->string()->description('Show only the events of this environment.'),
            'release' => $schema->string()->description('Show only the events of this release.'),
            'per_page' => $schema->integer()->description('The page size, from 1 to 100. The default is 25.'),
            'cursor' => $schema->string()->description('The meta.next_cursor or meta.prev_cursor value of the last call. Send it to read that page.'),
        ];
    }
}
