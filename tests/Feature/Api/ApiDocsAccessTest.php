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

    public function test_each_link_in_llms_txt_and_skill_md_opens(): void
    {
        $text = $this->get('/llms.txt')->assertOk()->getContent().$this->get('/skill.md')->assertOk()->getContent();

        preg_match_all('/\]\((https?:\/\/[^)\s]+)\)/', (string) $text, $matches);

        $this->assertContains(url('/docs/api'), $matches[1]);

        foreach (array_unique($matches[1]) as $link) {
            $this->get($link)->assertOk();
        }
    }
}
