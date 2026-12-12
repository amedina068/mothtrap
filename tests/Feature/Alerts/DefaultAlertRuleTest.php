<?php

namespace Tests\Feature\Alerts;

use App\Actions\Projects\CreateProject;
use App\Enums\SignalKind;
use App\Models\AlertRule;
use App\Models\Organization;
use App\Models\Project;
use App\Models\ProjectKey;
use Illuminate\Foundation\Testing\RefreshDatabase;
use RuntimeException;
use Tests\TestCase;

/**
 * A new project gets a "New issues" alert rule, so a fresh install has a
 * rule to send to when the admin adds a channel.
 */
class DefaultAlertRuleTest extends TestCase
{
    use RefreshDatabase;

    public function test_a_new_project_gets_one_new_issues_rule(): void
    {
        $project = app(CreateProject::class)->handle(Organization::factory()->create(), 'Checkout');

        $rule = $project->alertRules()->sole();
        $this->assertSame('New issues', $rule->name);
        $this->assertSame(SignalKind::NewIssue, $rule->trigger);
        $this->assertTrue($rule->is_active);
        $this->assertNull($rule->environment);
        $this->assertNull($rule->min_level);
        $this->assertSame(0, $rule->channels()->count());
    }

    public function test_a_failed_rule_insert_creates_no_project(): void
    {
        $organization = Organization::factory()->create();
        AlertRule::creating(fn () => throw new RuntimeException('The rule insert failed.'));

        $error = null;

        try {
            app(CreateProject::class)->handle($organization, 'Checkout');
        } catch (RuntimeException $exception) {
            $error = $exception->getMessage();
        }

        $this->assertSame('The rule insert failed.', $error);

        $this->assertSame(0, Project::query()->count());
        $this->assertSame(0, ProjectKey::query()->count());
        $this->assertSame(0, AlertRule::query()->count());
    }

    public function test_an_existing_project_gets_no_rule_after_migrate(): void
    {
        $project = Project::factory()->create();

        $this->artisan('migrate')->assertExitCode(0);

        $this->assertSame(0, $project->alertRules()->count());
    }
}
