<?php

namespace Tests\Feature\Instance;

use App\Models\User;
use App\Support\InstanceSetup;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Tests\Concerns\RunsJsonCommands;
use Tests\TestCase;

class SetupUrlCommandTest extends TestCase
{
    use RefreshDatabase, RunsJsonCommands;

    public function test_it_prints_the_setup_url_as_one_line(): void
    {
        $this->artisan('rustybar:setup-url')
            ->expectsOutput('http://localhost:8080/setup?token='.InstanceSetup::token())
            ->assertSuccessful();
    }

    public function test_the_json_output_has_the_url(): void
    {
        [$exitCode, $json] = $this->runJson('rustybar:setup-url');

        $this->assertSame(0, $exitCode);
        $this->assertTrue($json['data']['setup_needed']);
        $this->assertSame('http://localhost:8080/setup?token='.InstanceSetup::token(), $json['data']['url']);
    }

    public function test_the_token_stays_the_same_between_two_reads(): void
    {
        $this->artisan('rustybar:setup-url')->assertSuccessful();

        $this->assertSame(InstanceSetup::token(), InstanceSetup::token());
        $this->artisan('rustybar:setup-url')
            ->expectsOutput('http://localhost:8080/setup?token='.InstanceSetup::token())
            ->assertSuccessful();
    }

    public function test_rotate_makes_a_new_token_so_an_old_url_stops_working(): void
    {
        $nonceFile = sys_get_temp_dir().'/rustybar-setup-nonce-'.bin2hex(random_bytes(4)).'/setup_nonce';
        config(['rustybar.setup.nonce_file' => $nonceFile]);
        $old = InstanceSetup::token();

        // The boot script runs this command on each start of the container.
        $this->artisan('rustybar:setup-url --rotate')->assertSuccessful();

        $new = InstanceSetup::token();
        $this->assertNotSame($old, $new);
        $this->assertFalse(InstanceSetup::tokenMatches($old));
        $this->assertTrue(InstanceSetup::tokenMatches($new));
        $this->followingRedirects()->get('/setup?token='.$old)->assertInertia(fn ($page) => $page->where('tokenIsValid', false));
        $this->followingRedirects()->get('/setup?token='.$new)->assertInertia(fn ($page) => $page->where('tokenIsValid', true));

        // The nonce file is private: mode 600 in a folder with mode 700.
        $this->assertSame('600', decoct(fileperms($nonceFile) & 0777));
        $this->assertMatchesRegularExpression('/^[0-9a-f]{32}$/', trim((string) file_get_contents($nonceFile)));

        // The token does not hold the nonce or the key.
        $this->assertStringNotContainsString(trim((string) file_get_contents($nonceFile)), $new);

        @unlink($nonceFile);
        @rmdir(dirname($nonceFile));
    }

    public function test_the_token_depends_on_the_app_key_and_the_nonce(): void
    {
        $token = InstanceSetup::token();

        config(['app.key' => 'base64:'.base64_encode(random_bytes(32))]);

        $this->assertNotSame($token, InstanceSetup::token());
    }

    public function test_it_prints_no_url_after_the_setup(): void
    {
        User::factory()->create();

        [$exitCode, $json] = $this->runJson('rustybar:setup-url');

        $this->assertSame(0, $exitCode);
        $this->assertFalse($json['data']['setup_needed']);
        $this->assertNull($json['data']['url']);
    }
}
