<?php
require getcwd().'/vendor/autoload.php';
$app = require getcwd().'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
$channel = new App\Models\NotificationChannel;
$channel->forceFill(['config' => ['url' => 'https://example.com/hooks/abc?token=1', 'secret' => 'whsec_'.str_repeat('a', 40)]]);
echo json_encode(['source' => 'php-final '.trim(shell_exec('git rev-parse HEAD')), 'app_key' => config('app.key'), 'config' => $channel->getAttributes()['config'], 'plain' => $channel->config], JSON_PRETTY_PRINT|JSON_UNESCAPED_SLASHES)."\n";
