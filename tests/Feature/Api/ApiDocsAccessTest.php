<?php

namespace Tests\Feature\Api;

use App\Models\Organization;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use PHPUnit\Framework\Attributes\DataProvider;
use Tests\TestCase;

/**
 * The API reference describes a public API and holds no data. The OpenAPI
 * file is also in the public repository. Each caller can read it, because
 * llms.txt sends agents and developers to it.
 */
class ApiDocsAccessTest extends TestCase
{
    use RefreshDatabase;

    /**
     * @return array<string, array{string}>
     */
    public static function docsUrls(): array
    {
        return [
            'reference page' => ['/docs/api'],
            'OpenAPI document' => ['/docs/api.json'],
        ];
    }

    #[DataProvider('docsUrls')]
    public function test_a_guest_can_read_the_api_reference(string $url): void
    {
        $this->get($url)->assertOk();
    }

    #[DataProvider('docsUrls')]
    public function test_an_owner_and_a_member_can_read_the_api_reference(string $url): void
    {
        $organization = Organization::factory()->create();
        $owner = User::factory()->create();
        $member = User::factory()->create();
        $organization->users()->attach($owner->id, ['role' => Organization::ROLE_OWNER]);
        $organization->users()->attach($member->id, ['role' => Organization::ROLE_MEMBER]);

        $this->actingAs($owner)->get($url)->assertOk();
        $this->actingAs($member)->get($url)->assertOk();
    }

    /**
     * The docs are public, so the Scramble dev tools must not load on a debug
     * instance. They show diagnostics of the code. Only SCRAMBLE_DEV_TOOLS=true
     * turns them on.
     */
    public function test_the_dev_tools_stay_off_when_app_debug_is_on(): void
    {
        $saved = ['APP_DEBUG' => getenv('APP_DEBUG'), 'SCRAMBLE_DEV_TOOLS' => getenv('SCRAMBLE_DEV_TOOLS')];
        $this->setEnv('APP_DEBUG', 'true');
        $this->setEnv('SCRAMBLE_DEV_TOOLS', null);

        try {
            $this->refreshApplication();

            $this->assertTrue(config('app.debug'));
            $this->assertFalse(config('scramble.dev_tools.enabled'));
            $this->get('/_scramble/dev-tools/devtools.js')->assertNotFound();
        } finally {
            foreach ($saved as $name => $value) {
                $this->setEnv($name, $value === false ? null : $value);
            }
        }
    }

    public function test_each_link_in_llms_txt_and_skill_md_opens(): void
    {
        $text = $this->get('/llms.txt')->assertOk()->getContent().$this->get('/skill.md')->assertOk()->getContent();

        preg_match_all('/\]\((https?:\/\/[^)\s]+)\)/', (string) $text, $matches);

        $this->assertContains(url('/docs/api'), $matches[1]);

        foreach (array_unique($matches[1]) as $link) {
            $this->get($link)->assertOk();
        }
    }

    private function setEnv(string $name, ?string $value): void
    {
        if ($value === null) {
            putenv($name);
            unset($_ENV[$name], $_SERVER[$name]);

            return;
        }

        putenv("{$name}={$value}");
        $_ENV[$name] = $value;
        $_SERVER[$name] = $value;
    }
}
