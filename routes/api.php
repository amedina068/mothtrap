<?php

use App\Http\Controllers\Api\V1\EventController;
use App\Http\Controllers\Api\V1\IssueController;
use App\Http\Controllers\Api\V1\ProjectController;
use App\Http\Controllers\Api\V1\ReleaseController;
use App\Http\Middleware\EnsureTokenAbility;
use Illuminate\Support\Facades\Route;

/*
 * The REST API. Each request needs a Sanctum token as a bearer token. A
 * token with a list of abilities can call only the routes of those
 * abilities. docs/api/openapi.yaml describes each route. A route with a
 * project and a child record finds the child only in that project.
 *
 * The ingest routes /api/{id}/envelope/, /api/{id}/store/ and /api/1/item/
 * go to the Rust ingest. NGINX sends them there, so Laravel never sees them.
 */
Route::pattern('project', '[0-9]+');
Route::pattern('issue', '[0-9]+');

Route::middleware(['auth:sanctum', 'throttle:api'])
    ->prefix('v1')
    ->name('api.v1.')
    ->scopeBindings()
    ->group(function (): void {
        $can = fn (string $ability): string => EnsureTokenAbility::class.':'.$ability;

        Route::get('projects', [ProjectController::class, 'index'])->middleware($can('projects:read'))->name('projects.index');
        Route::post('projects', [ProjectController::class, 'store'])->middleware($can('projects:write'))->name('projects.store');
        Route::get('projects/{project}', [ProjectController::class, 'show'])->middleware($can('projects:read'))->name('projects.show');
        Route::patch('projects/{project}', [ProjectController::class, 'update'])->middleware($can('projects:write'))->name('projects.update');

        Route::get('projects/{project}/issues', [IssueController::class, 'index'])->middleware($can('issues:read'))->name('projects.issues.index');
        Route::get('projects/{project}/events/{eventId}', [EventController::class, 'show'])->middleware($can('issues:read'))->name('projects.events.show');
        Route::get('projects/{project}/releases', [ReleaseController::class, 'index'])->middleware($can('releases:read'))->name('projects.releases.index');

        Route::get('issues/{issue}', [IssueController::class, 'show'])->middleware($can('issues:read'))->name('issues.show');
        Route::patch('issues/{issue}', [IssueController::class, 'update'])->middleware($can('issues:write'))->name('issues.update');
        Route::get('issues/{issue}/events', [IssueController::class, 'events'])->middleware($can('issues:read'))->name('issues.events.index');
        Route::get('issues/{issue}/comments', [IssueController::class, 'comments'])->middleware($can('issues:read'))->name('issues.comments.index');
        Route::post('issues/{issue}/comments', [IssueController::class, 'comment'])->middleware($can('issues:write'))->name('issues.comments.store');
    });
