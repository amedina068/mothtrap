<?php

namespace Tests\Feature\Dashboard;

use App\Models\Issue;
use App\Models\Organization;
use App\Models\OrganizationInvitation;
use App\Models\User;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Inertia\Support\SessionKey;
use Inertia\Testing\AssertableInertia as Assert;
use Tests\Concerns\CreatesWorkspace;
use Tests\TestCase;

class MembersTest extends TestCase
{
    use CreatesWorkspace;
    use RefreshDatabase;

    public function test_the_members_page(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_ADMIN);
        OrganizationInvitation::factory()->for($organization)->create(['email' => 'new@example.com']);

        $this->actingAs($user)->get('/members')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('members/Index')
                ->has('members', 1)
                ->where('members.0.role', 'admin')
                ->where('invitations.0.email', 'new@example.com')
                ->where('can.manage', true)
                ->where('can.manageOwners', false));
    }

    /**
     * Only an owner or an admin sees the member emails and the open
     * invitations. A member sees the names and the roles.
     */
    public function test_a_member_sees_no_member_email(): void
    {
        [$admin, , $organization] = $this->workspace(Organization::ROLE_ADMIN);
        $member = $this->memberOf($organization);
        OrganizationInvitation::factory()->for($organization)->create(['email' => 'new@example.com']);

        $this->actingAs($member)->get('/members')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->has('members', 2)
                ->has('members.0', fn (Assert $row) => $row->hasAll(['id', 'name', 'role', 'joined_at'])->missing('email'))
                ->has('invitations', 0)
                ->where('can.manage', false));

        $this->actingAs($admin)->get('/members')
            ->assertInertia(fn (Assert $page) => $page
                ->where('members', fn ($members): bool => collect($members)->pluck('email')->contains($member->email))
                ->where('invitations.0.email', 'new@example.com'));
    }

    public function test_an_admin_makes_an_invitation_link(): void
    {
        [$user, , $organization] = $this->workspace(Organization::ROLE_ADMIN);

        $response = $this->actingAs($user)->post('/members/invitations', ['email' => 'Dev@Example.com', 'role' => 'member']);

        $response->assertRedirect()->assertSessionHasNoErrors()->assertInertiaFlash('invitation.email', 'dev@example.com');
        $invitation = OrganizationInvitation::query()->sole();

        // The link holds the token, and the table holds only its hash.
        $url = session(SessionKey::FLASH_DATA)['invitation']['url'];
        // The page shows the expiry of the server, not a fixed text.
        $this->assertSame(
            $invitation->expires_at->copy()->utc()->format('Y-m-d\TH:i:s\Z'),
            session(SessionKey::FLASH_DATA)['invitation']['expires_at'],
        );
        $token = basename((string) parse_url($url, PHP_URL_PATH));
        $this->assertSame(OrganizationInvitation::hashToken($token), $invitation->token_hash);
        $this->get($url)->assertOk();
        $this->assertSame('dev@example.com', $invitation->email);
        $this->assertSame($organization->id, $invitation->organization_id);

        $this->assertNotNull($invitation->token_hash);
        $this->assertSame(64, strlen($invitation->token_hash));
    }

    public function test_an_admin_cannot_invite_an_owner(): void
    {
        [$user] = $this->workspace(Organization::ROLE_ADMIN);

        $this->actingAs($user)->post('/members/invitations', ['email' => 'boss@example.com', 'role' => 'owner'])->assertForbidden();
    }

    public function test_a_member_cannot_invite(): void
    {
        [$user] = $this->workspace(Organization::ROLE_MEMBER);

        $this->actingAs($user)->post('/members/invitations', ['email' => 'x@example.com', 'role' => 'member'])->assertForbidden();
    }

    public function test_a_guest_accepts_an_invitation_with_a_new_account(): void
    {
        [, $project, $organization] = $this->workspace();
        OrganizationInvitation::factory()->for($organization)->withToken('the-token')->create(['email' => 'dev@example.com', 'role' => 'admin']);

        $this->get('/invitations/the-token')
            ->assertOk()
            ->assertInertia(fn (Assert $page) => $page
                ->component('auth/AcceptInvitation')
                ->where('mode', 'new')
                ->where('invitation.organization', 'Acme'));

        $this->post('/invitations/the-token', [
            'name' => 'Dev Example',
            'password' => 'a-long-password',
            'password_confirmation' => 'a-long-password',
        ])->assertRedirect('/projects');

        $user = User::query()->where('email', 'dev@example.com')->sole();
        $this->assertAuthenticatedAs($user);
        $this->assertSame('admin', $user->roleIn($organization));
        $this->assertNotNull($user->email_verified_at);
        $this->assertNotNull(OrganizationInvitation::query()->sole()->accepted_at);

        // The link works one time.
        $this->post('/logout');
        $this->get('/invitations/the-token')->assertInertia(fn (Assert $page) => $page->where('invitation', null));
        $this->assertSame(1, $project->organization->users()->where('email', 'dev@example.com')->count());
    }

    /**
     * The accept page holds the token in its URL. An encrypted history entry
     * keeps the page out of the plain `history.state` of the browser.
     */
    public function test_the_accept_page_encrypts_its_history_entry(): void
    {
        [, , $organization] = $this->workspace();
        OrganizationInvitation::factory()->for($organization)->withToken('history-token')->create(['email' => 'dev@example.com']);

        $page = $this->get('/invitations/history-token')->assertOk()->viewData('page');
        $this->assertTrue($page['encryptHistory'] ?? false);

        $used = $this->get('/invitations/no-such-token')->assertOk()->viewData('page');
        $this->assertTrue($used['encryptHistory'] ?? false);
    }

    /**
     * Two requests with one link at the same time: the second request reads
     * the link before the first request marks it as used. The second request
     * must get a token error, not a second account or a server error.
     */
    public function test_a_link_that_another_request_used_first_gives_a_token_error(): void
    {
        [, , $organization] = $this->workspace();
        $invitation = OrganizationInvitation::factory()->for($organization)->withToken('race-token')->create(['email' => 'dev@example.com']);

        // The first read of the invitation is the check before the lock. At
        // that moment, the other request accepts the link.
        $raced = false;
        OrganizationInvitation::retrieved(function (OrganizationInvitation $read) use (&$raced): void {
            if (! $raced) {
                $raced = true;
                OrganizationInvitation::query()->whereKey($read->id)->update(['accepted_at' => now()]);
            }
        });

        $this->post('/invitations/race-token', [
            'name' => 'Dev Example',
            'password' => 'a-long-password',
            'password_confirmation' => 'a-long-password',
        ])->assertRedirect()->assertSessionHasErrors('token');

        $this->assertTrue($raced);
        $this->assertGuest();
        $this->assertFalse(User::query()->where('email', 'dev@example.com')->exists());
        $this->assertSame(1, $organization->users()->count());
        $this->assertNotNull($invitation->fresh()?->accepted_at);
    }

    public function test_an_expired_or_wrong_link_does_not_work(): void
    {
        [, , $organization] = $this->workspace();
        OrganizationInvitation::factory()->for($organization)->withToken('old-token')->create(['expires_at' => now()->subMinute()]);

        $this->get('/invitations/old-token')->assertInertia(fn (Assert $page) => $page->where('invitation', null));
        $this->get('/invitations/no-such-token')->assertInertia(fn (Assert $page) => $page->where('invitation', null));
        $this->post('/invitations/old-token', ['name' => 'X', 'password' => 'a-long-password', 'password_confirmation' => 'a-long-password'])
            ->assertSessionHasErrors('token');
    }

    public function test_a_logged_in_user_with_the_email_joins_with_one_click(): void
    {
        [, , $organization] = $this->workspace();
        $other = User::factory()->create(['email' => 'dev@example.com']);
        OrganizationInvitation::factory()->for($organization)->withToken('join-token')->create(['email' => 'dev@example.com']);

        $this->actingAs($other)->get('/invitations/join-token')->assertInertia(fn (Assert $page) => $page->where('mode', 'join'));
        $this->actingAs($other)->post('/invitations/join-token')->assertRedirect('/projects');

        $this->assertSame('member', $other->roleIn($organization));
    }

    public function test_another_logged_in_user_cannot_use_the_link(): void
    {
        [$owner, , $organization] = $this->workspace();
        OrganizationInvitation::factory()->for($organization)->withToken('someone-token')->create(['email' => 'dev@example.com']);

        $this->actingAs($owner)->post('/invitations/someone-token')->assertSessionHasErrors('token');
    }

    public function test_change_the_role_and_remove_a_member(): void
    {
        [$owner, $project, $organization] = $this->workspace();
        $member = $this->memberOf($organization);
        $issue = Issue::factory()->for($project)->create(['assigned_user_id' => $member->id]);

        $this->actingAs($owner)->patch("/members/{$member->id}", ['role' => 'admin'])->assertRedirect();
        $this->assertSame('admin', $member->roleIn($organization));

        $this->actingAs($owner)->delete("/members/{$member->id}")->assertRedirect();
        $this->assertNull($member->roleIn($organization));
        $this->assertNull($issue->fresh()->assigned_user_id);
    }

    public function test_the_last_owner_stays(): void
    {
        [$owner] = $this->workspace();

        $this->actingAs($owner)->patch("/members/{$owner->id}", ['role' => 'member'])->assertSessionHasErrors('role');
        $this->actingAs($owner)->delete("/members/{$owner->id}")->assertSessionHasErrors('role');
    }

    /**
     * Two owners who change each other at the same time must not leave the
     * organization with no owner. The owner check and the change run in one
     * transaction that locks the organization row first. SQLite has no row
     * locks, so the test checks the order of the queries in the transaction.
     */
    public function test_an_owner_role_change_locks_the_organization_before_the_change(): void
    {
        [$owner, , $organization] = $this->workspace();
        $second = $this->memberOf($organization, Organization::ROLE_OWNER);

        $this->assertLockBeforeChange(
            fn () => $this->actingAs($owner)->patch("/members/{$second->id}", ['role' => 'member'])->assertSessionHasNoErrors(),
            '/^update "organization_user" set "role" = /',
        );
        $this->assertSame(Organization::ROLE_MEMBER, $second->roleIn($organization));
    }

    public function test_an_owner_remove_locks_the_organization_before_the_change(): void
    {
        [$owner, , $organization] = $this->workspace();
        $second = $this->memberOf($organization, Organization::ROLE_OWNER);

        $this->assertLockBeforeChange(
            fn () => $this->actingAs($owner)->delete("/members/{$second->id}")->assertSessionHasNoErrors(),
            '/^delete from "organization_user" where /',
        );
        $this->assertNull($second->roleIn($organization));
    }

    /**
     * Runs $action and checks that the organization row is locked in a
     * transaction before the query that matches $change runs.
     */
    private function assertLockBeforeChange(callable $action, string $change): void
    {
        $base = DB::transactionLevel();
        $queries = [];

        DB::listen(function (QueryExecuted $query) use (&$queries, $base): void {
            if ($query->connection->transactionLevel() > $base) {
                $queries[] = $query->sql;
            }
        });

        $action();

        $lock = array_key_first(preg_grep('/^select .* from "organizations" where "organizations"\."id" in /', $queries) ?: []);
        $update = array_key_first(preg_grep($change, $queries) ?: []);

        $this->assertNotNull($lock, 'The organization row is not locked in the transaction.');
        $this->assertNotNull($update, 'The change does not run in the transaction.');
        $this->assertLessThan($update, $lock);

        if (DB::getDriverName() === 'pgsql') {
            $this->assertStringContainsString('for update', $queries[$lock]);
        }
    }

    public function test_an_admin_cannot_change_an_owner(): void
    {
        [$admin, , $organization] = $this->workspace(Organization::ROLE_ADMIN);
        $owner = $this->memberOf($organization, Organization::ROLE_OWNER);

        $this->actingAs($admin)->patch("/members/{$owner->id}", ['role' => 'member'])->assertForbidden();
        $this->actingAs($admin)->delete("/members/{$owner->id}")->assertForbidden();
    }

    public function test_revoke_an_invitation(): void
    {
        [$owner, , $organization] = $this->workspace();
        $invitation = OrganizationInvitation::factory()->for($organization)->create();
        $foreign = OrganizationInvitation::factory()->create();

        $this->actingAs($owner)->delete("/members/invitations/{$foreign->id}")->assertNotFound();
        $this->actingAs($owner)->delete("/members/invitations/{$invitation->id}")->assertRedirect();
        $this->assertModelMissing($invitation);
    }
}
