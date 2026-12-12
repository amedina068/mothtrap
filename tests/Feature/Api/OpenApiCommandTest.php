<?php

namespace Tests\Feature\Api;

use Dedoc\Scramble\Scramble;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Artisan;
use Symfony\Component\Yaml\Yaml;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

class OpenApiCommandTest extends TestCase
{
    use RefreshDatabase, RunsJsonCommands;

    public function test_json_writes_the_document_of_the_yaml_file(): void
    {
        $file = base_path('docs/api/openapi.yaml');
        $before = (string) file_get_contents($file);

        [$exit, $json] = $this->runJson('rustybar:openapi');

        $this->assertSame(0, $exit);
        $this->assertArrayHasKey('paths', $json['data']);
        // JSON has no 255.0: the YAML float and the JSON integer are equal.
        $this->assertEquals(Yaml::parse($before), $json['data']);
        // With --json the command writes no file.
        $this->assertSame($before, (string) file_get_contents($file));
    }

    public function test_json_masks_a_token_in_the_document(): void
    {
        $token = 'a1b2c3d4e5f60718293a4b5c6d7e8f90';
        Scramble::configure()->useConfig(array_replace_recursive(config('scramble'), ['info' => ['description' => "Send the token {$token}."]]));
        $masked = 'a1b2'.str_repeat('•', 28);

        [, $json, $raw] = $this->runJson('rustybar:openapi');

        $this->assertStringNotContainsString($token, $raw);
        $this->assertSame("Send the token {$masked}.", $json['data']['info']['description']);

        Artisan::call('rustybar:openapi', ['--stdout' => true]);
        $yaml = Artisan::output();
        $this->assertStringNotContainsString($token, $yaml);
        $this->assertStringContainsString($masked, $yaml);
    }
}
