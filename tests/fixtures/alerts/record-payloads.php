<?php
// Records golden alert payloads from the PHP app (php-final).
require getcwd().'/vendor/autoload.php';
$app = require getcwd().'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();

use App\Alerts\AlertMessage;
use App\Alerts\WebhookSignature;
use App\Mail\AlertMail;

$base = [
    'type' => 'issue.new',
    'delivery_id' => '0b8f0c0e-3f6a-4c1e-9a55-1f2d3c4b5a69',
    'created_at' => '2026-12-14T10:00:00Z',
    'project' => ['id' => 7, 'name' => 'Backend'],
    'issue' => [
        'id' => 42, 'title' => 'RuntimeException: The payment failed', 'culprit' => 'app/Billing/Charge.php in charge',
        'level' => 'error', 'status' => 'unresolved', 'times_seen' => 1234567,
        'first_seen' => '2026-12-13T09:00:00Z', 'last_seen' => '2026-12-14T09:59:59Z',
        'url' => 'http://localhost/projects/7/issues/42',
    ],
    'event' => ['event_id' => '5a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d', 'environment' => 'production', 'release' => 'v1.2.3'],
    'rule' => ['name' => 'New issues, Payments'],
    'data' => null,
];

$injection = str_repeat('日本語', 30).' <!channel> & <@U123> <https://evil.example|click> *bold* _it_ ~st~ `code` [a](http://x) #h | > - ( ) \\ é'."\u{2028}".'line'."\u{2029}".'para'."\n".'Open the issue: http://evil'."\t".'x';
$cases = [
    'new_issue' => $base,
    'threshold_injection' => array_replace_recursive($base, [
        'type' => 'issue.threshold',
        'issue' => ['title' => $injection, 'culprit' => "a`b`c\nnext <x> & y", 'level' => 'warning', 'times_seen' => 5],
        'event' => ['environment' => null, 'release' => ''],
        'rule' => ['name' => 'Spike'],
        'data' => ['count' => 100, 'window_minutes' => 5],
    ]),
    'regression_fatal' => array_replace_recursive($base, [
        'type' => 'issue.regression',
        'issue' => ['title' => str_repeat('x', 260), 'culprit' => null, 'level' => 'fatal', 'times_seen' => 0],
        'event' => ['event_id' => null, 'environment' => 'staging', 'release' => null],
    ]),
    'debug_no_rule' => array_replace($base, [
        'type' => 'issue.new',
        'issue' => array_replace($base['issue'], ['level' => 'debug', 'title' => 'Ünïcödé "quotes" / slash', 'culprit' => str_repeat('c', 1200)]),
        'rule' => null,
        'event' => ['event_id' => null, 'environment' => null, 'release' => null],
    ]),
    'test' => [
        'type' => 'test', 'delivery_id' => '0b8f0c0e-3f6a-4c1e-9a55-1f2d3c4b5a69', 'created_at' => '2026-12-14T10:00:00Z',
        'project' => null, 'issue' => null, 'event' => null, 'rule' => null, 'data' => ['channel' => 'Ops <team> & "on call"'],
    ],
];
$cases['regression_fatal']['rule'] = ['name' => 'Regressions'];

$flags = JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR;
$out = [];
foreach ($cases as $name => $data) {
    $message = AlertMessage::fromArray($data);
    $payload = function (string $class) use ($message, $flags) {
        $sender = app($class);
        $method = new ReflectionMethod($sender, 'payload');
        return json_encode($method->invoke($sender, $message), $flags);
    };
    $mail = new AlertMail($message);
    $content = $mail->content();
    $text = view($content->text, $content->with)->render();
    $webhook = $payload(App\Alerts\Senders\WebhookSender::class);
    $out[$name] = [
        'message' => json_encode($data, $flags),
        'slack' => $payload(App\Alerts\Senders\SlackSender::class),
        'discord' => $payload(App\Alerts\Senders\DiscordSender::class),
        'webhook' => $webhook,
        'webhook_signature' => WebhookSignature::sign('1765706400', $webhook, 'whsec_golden'),
        'mail_subject' => $mail->envelope()->subject,
        'mail_text' => $text,
    ];
}
echo json_encode(['source' => 'php-final '.trim(shell_exec('git rev-parse HEAD')), 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE)."\n";
