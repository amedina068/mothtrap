<?php

namespace Tests\Feature\Agent;

use App\Mcp\Servers\InstanceAdminServer;
use App\Mcp\Servers\RustybarServer;
use App\Mcp\Tools\CommentIssueTool;
use App\Support\TokenAbilities;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Artisan;
use ReflectionClass;
use Tests\TestCase;

/**
 * llms.txt and skill.md render from the code on each request, so they list
 * the MCP tools and the commands of this version. They work before the
 * setup, because an agent reads them to install the instance.
 */
class AgentDocsTest extends TestCase
{
    use RefreshDatabase;

    /**
     * @param  class-string  $server
     * @return list<string>
     */
    private static function toolNames(string $server): array
    {
        $tools = (new ReflectionClass($server))->getProperty('tools')->getDefaultValue();

        return array_map(fn (string $class): string => app($class)->name(), $tools);
    }

    public function test_llms_txt_lists_every_tool_and_every_command(): void
    {
        $response = $this->get('/llms.txt')->assertOk()->assertHeader('Content-Type', 'text/plain; charset=UTF-8');
        $text = $response->getContent();

        $this->assertStringStartsWith('# rustybar', $text);

        foreach ([...self::toolNames(RustybarServer::class), ...self::toolNames(InstanceAdminServer::class)] as $tool) {
            $this->assertStringContainsString("`{$tool}`", $text);
        }

        foreach (array_keys(Artisan::all()) as $command) {
            if (str_starts_with($command, 'rustybar:')) {
                $this->assertStringContainsString($command, $text);
            }
        }

        $this->assertStringContainsString('rustybar:install --name="Your Name" --email=you@example.com --with-token=agent --json', $text);
        $this->assertStringContainsString(url('/mcp'), $text);
        $this->assertStringContainsString('mcp:start rustybar-admin', $text);
        $this->assertStringContainsString(url('/skill.md'), $text);
        $this->assertStringContainsString('[API reference]('.url('/docs/api').')', $text);
    }

    public function test_llms_txt_explains_every_ability_that_the_cli_accepts(): void
    {
        $text = $this->get('/llms.txt')->assertOk()->getContent();

        foreach ([...TokenAbilities::PRODUCT, TokenAbilities::INSTANCE_ADMIN] as $ability) {
            $this->assertStringContainsString("`{$ability}`", $text);
        }

        $this->assertStringContainsString('Only an owner can get it, it must be the only ability of the token, and it expires in '.TokenAbilities::ADMIN_MAX_DAYS.' days or less.', $text);
    }

    public function test_the_agent_docs_say_that_a_comment_is_not_idempotent(): void
    {
        $this->assertStringContainsString('Each call adds a new comment.', app(CommentIssueTool::class)->description());
        $this->assertStringContainsString('Each call adds a new comment.', $this->get('/llms.txt')->assertOk()->getContent());
        $this->assertStringContainsString('Each request adds a new comment.', (string) file_get_contents(base_path('docs/api/openapi.yaml')));
    }

    public function test_skill_md_is_an_agent_skill_with_the_server_workflow(): void
    {
        $response = $this->get('/skill.md')->assertOk()->assertHeader('Content-Type', 'text/markdown; charset=UTF-8');
        $text = $response->getContent();

        $this->assertMatchesRegularExpression('/\A---\nname: rustybar\ndescription: .+\n---\n/', $text);
        $this->assertStringContainsString(RustybarServer::INSTRUCTIONS, $text);
        $this->assertStringContainsString('claude mcp add --transport http rustybar '.url('/mcp'), $text);

        foreach (self::toolNames(RustybarServer::class) as $tool) {
            $this->assertStringContainsString("`{$tool}`", $text);
        }
    }
}
