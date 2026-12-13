<?php

namespace App\Console\Commands;

use App\Console\Commands\Concerns\WritesJsonOutput;
use App\Models\Organization;
use App\Support\DemoData;
use App\Support\Instance\LoginLink;
use Illuminate\Console\Command;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;

/**
 * Seeds a demo organization for screenshots and for a first look at the
 * dashboard. It never changes the other organizations.
 */
class DemoCommand extends Command
{
    use WritesJsonOutput;

    protected $signature = 'rustybar:demo
        {--email=ana@example.com : The email of the demo owner. An existing user is reused}
        {--password= : The password of a new demo owner. Default: a random password}
        {--fresh : Delete the demo organization first, then seed it again}
        {--json : Write one JSON object to stdout}';

    protected $description = 'Seed a demo organization with 2 projects, about 30 issues and their events';

    public function handle(): int
    {
        $existing = Organization::query()->where('slug', DemoData::ORGANIZATION_SLUG)->first();

        if ($existing !== null && ! $this->option('fresh')) {
            return $this->failWith(
                self::EXIT_CONFLICT,
                'demo_exists',
                'The demo organization exists.',
                'Run the command again with --fresh to seed it again.',
                ['status' => 'exists', 'organization_id' => $existing->id],
            );
        }

        if ($existing !== null) {
            $this->deleteOrganization($existing);
        }

        $password = (string) ($this->option('password') ?: Str::password(20));
        $result = DemoData::seed((string) $this->option('email'), $password);

        $data = [
            'status' => 'created',
            'organization_id' => $result['organization']->id,
            'email' => $result['owner']->email,
            'password' => $result['owner']->wasRecentlyCreated ? $password : null,
            'login_url' => LoginLink::create($result['owner']),
            'projects' => $result['projects'],
            'issues' => $result['issues'],
            'events' => $result['events'],
        ];

        if (! $this->wantsJson()) {
            $this->components->info("Seeded {$data['projects']} projects, {$data['issues']} issues and {$data['events']} events.");
            $this->components->twoColumnDetail('Email', $data['email']);

            if ($data['password'] !== null) {
                $this->components->twoColumnDetail('Password', $data['password']);
            }

            $this->components->twoColumnDetail('Login URL (one time)', $data['login_url']);
        }

        return $this->respond(self::EXIT_OK, $data);
    }

    private function deleteOrganization(Organization $organization): void
    {
        DB::transaction(function () use ($organization): void {
            $projects = $organization->projects()->pluck('id');

            DB::table('event_tags')->whereIn('project_id', $projects)->delete();
            DB::table('events')->whereIn('project_id', $projects)->delete();
            DB::table('issue_hourly_counts')->whereIn('project_id', $projects)->delete();
            DB::table('issue_environments')->whereIn('project_id', $projects)->delete();
            DB::table('issue_releases')->whereIn('project_id', $projects)->delete();
            DB::table('issue_signals')->whereIn('project_id', $projects)->delete();
            $organization->delete();
        });
    }
}
