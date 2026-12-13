<?php

use App\Http\Controllers\InvitationController;
use App\Http\Controllers\LoginLinkController;
use App\Http\Controllers\Organization\MemberController;
use App\Http\Controllers\Organization\NotificationChannelController;
use App\Http\Controllers\Projects\AlertRuleController;
use App\Http\Controllers\Projects\FirstEventController;
use App\Http\Controllers\Projects\IssueController;
use App\Http\Controllers\Projects\IssueStateController;
use App\Http\Controllers\Projects\ProjectController;
use App\Http\Controllers\Projects\ProjectKeyController;
use App\Http\Controllers\Projects\ProjectSettingsController;
use App\Http\Controllers\Projects\ReleaseController;
use App\Http\Controllers\SetupController;
use App\Support\InstanceSetup;
use Illuminate\Support\Facades\Route;

// The record ids in the dashboard URLs are numbers. Postgres refuses a text
// value for a bigint column, so a route with a bad id answers 404, not 500.
foreach (['project', 'issue', 'key', 'environment', 'alertRule', 'channel', 'member', 'invitation'] as $parameter) {
    Route::pattern($parameter, '[0-9]+');
}

Route::get('/', function () {
    return auth()->check()
        ? redirect()->route('dashboard')
        : redirect()->route('login');
})->name('home');

// The first-run page. It creates the owner, the organization and the first
// project, and closes when a user exists.
Route::middleware(['guest', 'throttle:10,1'])->group(function () {
    Route::get('setup', [SetupController::class, 'show'])->name('setup.show');
    Route::post('setup', [SetupController::class, 'store'])->name('setup.store');

    // No public sign-up. A new instance sends /register to the setup page.
    // After that, the route answers 404, and new users join by invitation.
    Route::match(['get', 'post'], 'register', fn () => InstanceSetup::isNeeded()
        ? redirect('/setup')
        : abort(404));
});

// The one-time login link that `rustybar:install` returns.
Route::get('login/link/{user}/{nonce}', LoginLinkController::class)
    ->whereNumber('user')
    ->middleware('throttle:10,1')
    ->name('login.link');

// The invitation link. A guest makes an account, and a logged-in user
// joins with one click.
Route::middleware('throttle:20,1')->group(function () {
    Route::get('invitations/{token}', [InvitationController::class, 'show'])->name('invitations.show');
    Route::post('invitations/{token}', [InvitationController::class, 'accept'])->name('invitations.accept');
});

Route::middleware(['auth', 'verified'])->group(function () {
    Route::redirect('dashboard', '/projects')->name('dashboard');

    // The organization: projects, members and notification channels.
    Route::get('projects', [ProjectController::class, 'index'])->name('projects.index');
    Route::get('projects/create', [ProjectController::class, 'create'])->name('projects.create');
    Route::post('projects', [ProjectController::class, 'store'])->name('projects.store');

    Route::get('members', [MemberController::class, 'index'])->name('members.index');
    Route::post('members/invitations', [MemberController::class, 'invite'])->name('members.invite');
    Route::delete('members/invitations/{invitation}', [MemberController::class, 'revokeInvitation'])->name('members.invitations.destroy');
    Route::patch('members/{member}', [MemberController::class, 'updateRole'])->name('members.update');
    Route::delete('members/{member}', [MemberController::class, 'remove'])->name('members.destroy');

    Route::get('channels', [NotificationChannelController::class, 'index'])->name('channels.index');
    Route::post('channels', [NotificationChannelController::class, 'store'])->name('channels.store');
    Route::patch('channels/{channel}', [NotificationChannelController::class, 'update'])->name('channels.update');
    Route::delete('channels/{channel}', [NotificationChannelController::class, 'destroy'])->name('channels.destroy');
    Route::post('channels/{channel}/test', [NotificationChannelController::class, 'test'])
        ->middleware('throttle:10,1')
        ->name('channels.test');

    // One project. A project of another organization answers 404.
    Route::prefix('projects/{project}')->whereNumber('project')->scopeBindings()->group(function () {
        Route::get('/', [ProjectController::class, 'show'])->name('projects.show');

        // The first-run page: the DSN, the SDK snippets and a test command.
        // It polls until the first event arrives.
        Route::get('first-event', FirstEventController::class)->name('projects.first-event');

        Route::get('issues', [IssueController::class, 'index'])
            ->middleware('throttle:issues-fresh')
            ->name('projects.issues.index');
        Route::post('issues/bulk', [IssueStateController::class, 'bulk'])->name('projects.issues.bulk');
        Route::get('issues/{issue}', [IssueController::class, 'show'])->whereNumber('issue')->name('projects.issues.show');
        Route::post('issues/{issue}/status', [IssueStateController::class, 'status'])->name('projects.issues.status');
        Route::post('issues/{issue}/assignee', [IssueStateController::class, 'assign'])->name('projects.issues.assign');
        Route::post('issues/{issue}/comments', [IssueStateController::class, 'comment'])->name('projects.issues.comments.store');

        Route::get('releases', [ReleaseController::class, 'index'])->name('projects.releases.index');

        Route::get('alerts', [AlertRuleController::class, 'index'])->name('projects.alerts.index');
        Route::post('alerts', [AlertRuleController::class, 'store'])->name('projects.alerts.store');
        Route::patch('alerts/{alertRule}', [AlertRuleController::class, 'update'])->name('projects.alerts.update');
        Route::delete('alerts/{alertRule}', [AlertRuleController::class, 'destroy'])->name('projects.alerts.destroy');

        Route::get('keys', [ProjectKeyController::class, 'index'])->name('projects.keys.index');
        Route::post('keys', [ProjectKeyController::class, 'store'])->name('projects.keys.store');
        Route::patch('keys/{key}', [ProjectKeyController::class, 'update'])->name('projects.keys.update');
        Route::post('keys/{key}/rotate', [ProjectKeyController::class, 'rotate'])->name('projects.keys.rotate');
        Route::post('keys/{key}/reveal', [ProjectKeyController::class, 'reveal'])
            ->middleware('password.confirm')
            ->name('projects.keys.reveal');

        Route::get('settings', [ProjectSettingsController::class, 'edit'])->name('projects.settings.edit');
        Route::patch('settings', [ProjectSettingsController::class, 'update'])->name('projects.settings.update');
        Route::patch('environments/{environment}', [ProjectSettingsController::class, 'environment'])->name('projects.environments.update');
        Route::delete('/', [ProjectSettingsController::class, 'destroy'])->name('projects.destroy');
    });
});

require __DIR__.'/settings.php';
