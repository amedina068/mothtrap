<?php

namespace App\Http\Controllers\Organization;

use App\Alerts\AlertMessage;
use App\Alerts\ChannelSenders;
use App\Alerts\ChannelSendFailed;
use App\Alerts\Senders\EmailSender;
use App\Alerts\WebhookUrlRefused;
use App\Http\Controllers\Controller;
use App\Models\NotificationChannel;
use App\Models\Organization;
use App\Support\CurrentOrganization;
use App\Support\IssueDetail;
use Illuminate\Http\Client\ConnectionException;
use Illuminate\Http\Client\RequestException;
use Illuminate\Http\RedirectResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Log;
use Illuminate\Validation\Rule;
use Inertia\Inertia;
use Inertia\Response;
use Symfony\Component\Mailer\Exception\TransportExceptionInterface;
use Throwable;

/**
 * The notification channels of the organization. The alert rules of each
 * project send to them. The sender of each type (see ChannelSenders) owns
 * the rules, the config and the form fields of that type.
 */
class NotificationChannelController extends Controller
{
    public function __construct(private ChannelSenders $senders) {}

    public function index(Request $request): Response
    {
        $organization = CurrentOrganization::orFail($request->user());
        $canManage = Gate::allows('manageChannels', $organization);

        return Inertia::render('channels/Index', [
            'channels' => $organization->notificationChannels()->withCount('alertRules')->orderBy('name')->get()
                ->map(fn (NotificationChannel $channel): array => [
                    'id' => $channel->id,
                    'type' => $channel->type,
                    'name' => $channel->name,
                    'is_active' => $channel->is_active,
                    'target' => $this->senders->find($channel->type)?->target($channel) ?? '',
                    'editable' => $canManage ? $this->senders->find($channel->type)?->editable($channel) : null,
                    'last_error' => $channel->last_error,
                    'last_error_at' => IssueDetail::time($channel->last_error_at),
                    'rules_count' => $channel->alert_rules_count,
                ])->all(),
            'types' => $this->senders->types(),
            'fields' => $this->senders->fields(),
            'can' => ['manage' => $canManage],
        ]);
    }

    public function store(Request $request): RedirectResponse
    {
        $organization = $this->authorizeManage($request);
        $input = $this->validated($request, null);
        $config = $this->senders->for($input['type'])->config($input, null);

        $organization->notificationChannels()->create([
            'type' => $input['type'],
            'name' => trim($input['name']),
            'config' => $config,
            'is_active' => true,
        ]);

        $this->flashNewSecret($config, []);
        Inertia::flash('toast', ['type' => 'success', 'message' => 'Channel created. Send a test notification to check it.']);

        return back();
    }

    public function update(Request $request, NotificationChannel $channel): RedirectResponse
    {
        $organization = $this->authorizeManage($request);
        abort_unless($channel->organization_id === $organization->id, 404);

        $input = $this->validated($request, $channel);
        $config = $this->senders->for($channel->type)->config($input, $channel);
        $previous = $channel->config;

        $channel->forceFill([
            'name' => trim($input['name']),
            'config' => $config,
            'is_active' => $request->boolean('is_active', $channel->is_active),
        ])->save();

        $this->flashNewSecret($config, $previous);

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Channel saved.']);

        return back();
    }

    public function destroy(Request $request, NotificationChannel $channel): RedirectResponse
    {
        $organization = $this->authorizeManage($request);
        abort_unless($channel->organization_id === $organization->id, 404);

        $channel->delete();

        Inertia::flash('toast', ['type' => 'success', 'message' => 'Channel deleted.']);

        return back();
    }

    /**
     * Sends a test notification now, with no queue, and shows the result:
     * delivered, queued or logged. A failure shows a fixed sentence (see
     * failure()). The log keeps the full error.
     */
    public function test(Request $request, NotificationChannel $channel): RedirectResponse
    {
        $organization = $this->authorizeManage($request);
        abort_unless($channel->organization_id === $organization->id, 404);

        try {
            $this->senders->deliver($channel, AlertMessage::test($channel));
        } catch (ChannelSendFailed $exception) {
            Log::warning('The test notification of a channel failed.', ['channel_id' => $channel->id, 'exception' => $exception->getPrevious()]);
            Inertia::flash('toast', ['type' => 'error', 'message' => $this->failure($channel, $exception->getPrevious() ?? $exception)]);

            return back();
        }

        $sender = $this->senders->find($channel->type);

        Inertia::flash('toast', match (true) {
            ! $sender instanceof EmailSender => ['type' => 'success', 'message' => "Test notification delivered to {$channel->name}."],
            $sender->localTransport() === 'log' => ['type' => 'warning', 'message' => 'Test email logged, not sent. '.EmailSender::FIX],
            $sender->localTransport() !== null => ['type' => 'warning', 'message' => 'Test email kept in memory, not sent. '.EmailSender::FIX],
            default => ['type' => 'success', 'message' => "Test email queued. The mail server accepted it for {$channel->name}."],
        });

        return back();
    }

    /**
     * A fixed sentence for a failed test. It holds only a status code from
     * the destination. The answer and the text of the exception can hold a
     * token or data of an internal service, so the toast never shows them.
     */
    private function failure(NotificationChannel $channel, Throwable $exception): string
    {
        $destination = match ($channel->type) {
            NotificationChannel::TYPE_SLACK => 'Slack',
            NotificationChannel::TYPE_DISCORD => 'Discord',
            default => 'The webhook',
        };

        if ($exception instanceof RequestException) {
            $status = $exception->response->status();

            return match (true) {
                $status === 429 => "{$destination} returned HTTP 429. It limits the rate of messages. Try again in a minute.",
                $status >= 500 => "{$destination} returned HTTP {$status}. The destination has a problem. Try again later.",
                default => "{$destination} returned HTTP {$status}. Check the webhook URL.",
            };
        }

        return match (true) {
            $exception instanceof WebhookUrlRefused => 'The test was not sent. '.$exception->getMessage(),
            $exception instanceof ConnectionException => "{$destination} did not answer in 10 seconds, or rustybar could not connect to it.",
            $exception instanceof TransportExceptionInterface => 'The mail server refused the test email'.($exception->getCode() > 0 ? " (code {$exception->getCode()})" : '').'. Check the MAIL_* settings of this instance.',
            default => 'The test failed. The log of this instance has the error.',
        };
    }

    private function authorizeManage(Request $request): Organization
    {
        $organization = CurrentOrganization::orFail($request->user());
        Gate::authorize('manageChannels', $organization);

        return $organization;
    }

    /**
     * @return array<string, mixed>
     */
    private function validated(Request $request, ?NotificationChannel $channel): array
    {
        $type = $channel === null ? (string) $request->input('type') : $channel->type;

        $input = $request->validate([
            'type' => $channel === null ? ['required', 'string', Rule::in($this->senders->types())] : ['prohibited'],
            'name' => ['required', 'string', 'max:255'],
            'is_active' => ['sometimes', 'boolean'],
            ...($this->senders->find($type)?->rules($channel) ?? []),
        ]);

        return ['type' => $type] + $input;
    }

    /**
     * The sender makes the signing secret (the config key `secret`). The
     * page never gets it back, so a new secret shows one time, in the flash.
     *
     * @param  array<string, string>  $config
     * @param  array<string, mixed>  $previous  the config before the save
     */
    private function flashNewSecret(array $config, array $previous): void
    {
        $secret = $config['secret'] ?? null;

        if ($secret !== null && $secret !== ($previous['secret'] ?? null)) {
            Inertia::flash('channel_secret', $secret);
        }
    }
}
