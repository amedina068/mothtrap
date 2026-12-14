<?php

namespace Tests\Feature\Settings;

use App\Models\Organization;
use App\Models\User;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * QA-master-1: the last owner of an organization cannot delete the account.
 * An organization always keeps one owner, and the instance always keeps one
 * instance owner.
 */
class LastOwnerAccountDeleteTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const ERROR = 'You are the last owner of Acme. Make another member an owner first.';

    private const ONLY_MEMBER_ERROR = 'You are the only member of Acme. Invite a member and make them an owner first.';

    private const INSTANCE_ERROR = 'You are the only owner of this rustybar instance. Make another user an instance owner first.';

    public function test_the_last_owner_with_other_members_cannot_delete_the_account(): void
    {
        [$owner, , $organization] = $this->workspace();
        $member = $this->memberOf($organization);
        $this->memberOf($organization, Organization::ROLE_ADMIN);

        $this->actingAs($owner)
            ->from(route('profile.edit'))
            ->delete(route('profile.destroy'), ['password' => 'password'])
            ->assertRedirect(route('profile.edit'))
            ->assertSessionHasErrors(['password' => self::ERROR]);

        $this->assertAuthenticatedAs($owner);
        $this->assertNotNull($owner->fresh());
        $this->assertNotNull($organization->fresh());
        $this->assertSame(Organization::ROLE_OWNER, $owner->roleIn($organization));
        $this->assertSame(Organization::ROLE_MEMBER, $member->roleIn($organization));
    }

    public function test_the_last_owner_and_only_member_cannot_delete_the_account(): void
    {
        [$owner, $project, $organization] = $this->workspace();

        $this->actingAs($owner)
            ->from(route('profile.edit'))
            ->delete(route('profile.destroy'), ['password' => 'password'])
            ->assertRedirect(route('profile.edit'))
            ->assertSessionHasErrors(['password' => self::ONLY_MEMBER_ERROR]);

        $this->assertNotNull($owner->fresh());
        $this->assertNotNull($organization->fresh());
        $this->assertNotNull($project->fresh());
        $this->assertSame(1, $organization->users()->count());
    }

    public function test_a_wrong_password_gives_only_the_password_error(): void
    {
        [$owner] = $this->workspace();

        $this->actingAs($owner)
            ->from(route('profile.edit'))
            ->delete(route('profile.destroy'), ['password' => 'wrong-password'])
            ->assertSessionHasErrors(['password' => 'The password is incorrect.']);

        $this->assertNotNull($owner->fresh());
    }

    public function test_an_owner_can_delete_the_account_when_another_owner_stays(): void
    {
        [$owner, , $organization] = $this->workspace();
        $second = $this->memberOf($organization, Organization::ROLE_OWNER);

        $this->actingAs($owner)
            ->delete(route('profile.destroy'), ['password' => 'password'])
            ->assertSessionHasNoErrors()
            ->assertRedirect(route('home'));

        $this->assertGuest();
        $this->assertNull($owner->fresh());
        $this->assertNotNull($organization->fresh());
        $this->assertSame(
            [$second->id],
            $organization->users()->wherePivot('role', Organization::ROLE_OWNER)->pluck('users.id')->all(),
        );
    }

    public function test_a_member_who_is_not_an_owner_can_delete_the_account(): void
    {
        [$member, , $organization] = $this->workspace(Organization::ROLE_MEMBER);
        $this->memberOf($organization, Organization::ROLE_OWNER);

        $this->actingAs($member)
            ->delete(route('profile.destroy'), ['password' => 'password'])
            ->assertSessionHasNoErrors();

        $this->assertNull($member->fresh());
    }

    public function test_the_only_instance_owner_cannot_delete_the_account(): void
    {
        [$owner, , $organization] = $this->workspace();
        $owner->forceFill(['is_owner' => true])->save();
        $this->memberOf($organization, Organization::ROLE_OWNER);

        $this->actingAs($owner)
            ->from(route('profile.edit'))
            ->delete(route('profile.destroy'), ['password' => 'password'])
            ->assertRedirect(route('profile.edit'))
            ->assertSessionHasErrors(['password' => self::INSTANCE_ERROR]);

        $this->assertAuthenticatedAs($owner);
        $this->assertNotNull($owner->fresh());
    }

    public function test_an_instance_owner_can_delete_the_account_when_another_instance_owner_stays(): void
    {
        $owner = User::factory()->create();
        $owner->forceFill(['is_owner' => true])->save();
        User::factory()->create()->forceFill(['is_owner' => true])->save();

        $this->actingAs($owner)
            ->delete(route('profile.destroy'), ['password' => 'password'])
            ->assertSessionHasNoErrors()
            ->assertRedirect(route('home'));

        $this->assertNull($owner->fresh());
    }

    /**
     * Two owners who delete their accounts at the same time must not leave
     * the organization with no owner. The check and the delete run in one
     * transaction that locks the organization row and the instance owner
     * rows first. SQLite has no row locks, so this test checks the order of
     * the queries in the transaction. On Postgres, it also checks FOR UPDATE.
     */
    public function test_the_account_delete_locks_the_organization_and_the_instance_owners_before_the_delete(): void
    {
        [$owner, , $organization] = $this->workspace();
        $this->memberOf($organization, Organization::ROLE_OWNER);
        $base = DB::transactionLevel();

        $queries = $this->queries(fn () => $this->actingAs($owner)
            ->delete(route('profile.destroy'), ['password' => 'password'])
            ->assertSessionHasNoErrors());

        $organizationLock = $this->firstInTransaction($queries, $base, '/^select .* from "organizations" where "organizations"\."id" in /');
        $instanceLock = $this->firstInTransaction($queries, $base, '/^select .* from "users" where "is_owner" = /');
        $delete = $this->firstInTransaction($queries, $base, '/^delete from "users" where "id" = /');

        $this->assertNotNull($organizationLock, 'The organization row is not locked in the transaction.');
        $this->assertNotNull($instanceLock, 'The instance owner rows are not locked in the transaction.');
        $this->assertNotNull($delete, 'The user is not deleted in the transaction.');
        $this->assertLessThan($instanceLock, $organizationLock);
        $this->assertLessThan($delete, $instanceLock);

        if (DB::getDriverName() === 'pgsql') {
            $this->assertStringContainsString('for update', $queries[$organizationLock]['sql']);
            $this->assertStringContainsString('for update', $queries[$instanceLock]['sql']);
        }
    }

    /**
     * Runs $action and returns each query with the transaction level of the
     * connection when the query ran.
     *
     * @return list<array{sql: string, level: int}>
     */
    private function queries(callable $action): array
    {
        $queries = [];

        DB::listen(function (QueryExecuted $query) use (&$queries): void {
            $queries[] = ['sql' => $query->sql, 'level' => $query->connection->transactionLevel()];
        });

        $action();

        return $queries;
    }

    /**
     * @param  list<array{sql: string, level: int}>  $queries
     */
    private function firstInTransaction(array $queries, int $base, string $pattern): ?int
    {
        foreach ($queries as $index => $query) {
            if ($query['level'] > $base && preg_match($pattern, $query['sql']) === 1) {
                return $index;
            }
        }

        return null;
    }
}
