<?php

namespace App\Alerts\Senders;

use App\Alerts\AlertMessage;
use App\Models\NotificationChannel;

/**
 * One channel type. The sender owns the rules, the stored config and the form
 * fields of its type. To add a type, add one class and tag it with
 * `alerts.senders` in AppServiceProvider.
 *
 * @phpstan-type Field array{name: string, label: string, input: string, secret: bool, placeholder: string|null}
 * @phpstan-type Editable array<string, array{value: string|null, set: bool}>
 */
interface ChannelSender
{
    /**
     * The value of notification_channels.type.
     */
    public function type(): string;

    /**
     * The validation rules of the type fields. On an update, $channel is the
     * stored channel.
     *
     * @return array<string, mixed>
     */
    public function rules(?NotificationChannel $channel): array;

    /**
     * The config to store, from the validated input. On an update, an empty
     * secret field keeps the stored value.
     *
     * @param  array<string, mixed>  $validated
     * @return array<string, string>
     */
    public function config(array $validated, ?NotificationChannel $channel): array;

    /**
     * The destination for the channel list, with no secret part.
     */
    public function target(NotificationChannel $channel): string;

    /**
     * The values of the edit form. A secret field has a null value and a
     * flag that tells if a value is stored.
     *
     * @return Editable
     */
    public function editable(NotificationChannel $channel): array;

    /**
     * The inputs of the form.
     *
     * @return list<Field>
     */
    public function fields(): array;

    /**
     * A warning about the setup of this type, or null when the setup is good.
     */
    public function health(): ?string;

    /**
     * Sends the message. Throws an exception when the destination refuses
     * it, so the queue tries again.
     */
    public function send(NotificationChannel $channel, AlertMessage $message): void;
}
