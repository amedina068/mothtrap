<?php

namespace Tests\Feature\Settings;

use App\Models\Organization;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

/**
 * QA-master-1: the last owner of an organization cannot delete the account.
 * An organization always keeps one owner.
 */
class LastOwnerAccountDeleteTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    private const ERROR = 'You are the last owner of Acme. Make another member an owner first.';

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
            ->assertSessionHasErrors(['password' => self::ERROR]);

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
}
