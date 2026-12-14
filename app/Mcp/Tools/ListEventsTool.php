<?php

namespace App\Mcp\Tools;

use App\Models\Event;
use App\Models\Issue;
use App\Models\User;
use App\Support\EventPayload;
use App\Support\IssueDetail;
use App\Support\Page;
use App\Support\TokenAbilities;
use Illuminate\Contracts\JsonSchema\JsonSchema;
use Illuminate\Pagination\CursorPaginator;
use Illuminate\Support\Facades\DB;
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
    /** The largest page size. Each row costs one payload decode for the message. */
    private const MAX_PER_PAGE = 50;

    /** The columns of the page query. Only the returned rows get their payload read. */
    private const COLUMNS = ['id', 'event_id', 'received_at', 'occurred_at', 'environment', 'release', 'level', 'platform', 'user_id'];

    /** The pair table of each filter column. */
    private const PAIR_TABLES = ['environment' => 'issue_environments', 'release' => 'issue_releases'];

    public function ability(): string
    {
        return TokenAbilities::ISSUES_READ;
    }

    public function handle(Request $request): Response|ResponseFactory
    {
        return $this->run($request, function (User $user) use ($request): Response|ResponseFactory {
            $input = self::validateArguments($request, [
                'issue_id' => ['required', 'integer'],
                'environment' => ['nullable', 'string', 'max:64'],
                'release' => ['nullable', 'string', 'max:200'],
                'per_page' => ['nullable', 'integer', 'min:1', 'max:'.self::MAX_PER_PAGE],
                'cursor' => ['nullable', 'string'],
            ]);

            $issue = self::findIssue($user, (int) $input['issue_id']);

            if (! $issue) {
                return self::issueNotFound((int) $input['issue_id']);
            }

            $perPage = (int) ($input['per_page'] ?? Page::PER_PAGE);
            $filters = array_filter([
                'environment' => $input['environment'] ?? null,
                'release' => $input['release'] ?? null,
            ], fn (?string $value): bool => $value !== null && $value !== '');

            $events = self::hasPairs($issue, $filters)
                ? Page::cursorPaginate(
                    $issue->events()->getQuery()
                        ->select(self::COLUMNS)
                        ->where($filters)
                        ->orderByDesc('received_at')
                        ->orderByDesc('id'),
                    $perPage,
                    $input['cursor'] ?? null,
                )
                : new CursorPaginator([], $perPage);

            $messages = self::messages(collect($events->items())->pluck('id')->all());

            return self::ok(['issue' => ['id' => $issue->id, 'title' => $issue->title, 'times_seen' => $issue->times_seen]]
                + Page::fromCursor($events, collect($events->items())->map(fn (Event $event): array => [
                    'event_id' => $event->event_id,
                    'received_at' => IssueDetail::time($event->received_at),
                    'occurred_at' => IssueDetail::time($event->occurred_at),
                    'environment' => $event->environment,
                    'release' => $event->release,
                    'level' => $event->level->value,
                    'platform' => $event->platform,
                    'user_id' => $event->user_id,
                    'message' => $messages[$event->id] ?? null,
                ])->all()));
        });
    }

    /**
     * False when the issue has no event with the environment or the release
     * of a filter. The primary key of the pair table answers this, so the
     * tool does not scan the events of the issue for a value that it never
     * had.
     *
     * @param  array<string, string>  $filters
     */
    private static function hasPairs(Issue $issue, array $filters): bool
    {
        foreach ($filters as $column => $value) {
            if (! DB::table(self::PAIR_TABLES[$column])->where('issue_id', $issue->id)->where($column, $value)->exists()) {
                return false;
            }
        }

        return true;
    }

    /**
     * The message of each event by id. One query reads the payload of the
     * returned rows only.
     *
     * @param  array<int, mixed>  $ids
     * @return array<int, string|null>
     */
    private static function messages(array $ids): array
    {
        if ($ids === []) {
            return [];
        }

        return Event::query()->toBase()->whereIn('id', $ids)->pluck('payload', 'id')
            ->map(fn (mixed $payload): ?string => self::message($payload))
            ->all();
    }

    /**
     * The message of the exception that the app raised last, or the log
     * message.
     */
    private static function message(mixed $payload): ?string
    {
        try {
            $event = EventPayload::decode($payload);
        } catch (Throwable) {
            return null;
        }

        $exceptions = $event['exception']['values'] ?? [];

        if (is_array($exceptions) && $exceptions !== []) {
            $last = end($exceptions);

            return trim(($last['type'] ?? '').': '.($last['value'] ?? ''), ': ') ?: null;
        }

        return $event['message']['formatted'] ?? null;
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
            'per_page' => $schema->integer()->description('The page size, from 1 to 50. The default is 25.'),
            'cursor' => $schema->string()->description('The meta.next_cursor or meta.prev_cursor value of the last call. Send it to read that page.'),
        ];
    }
}
