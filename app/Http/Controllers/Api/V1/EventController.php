<?php

namespace App\Http\Controllers\Api\V1;

use App\Http\Controllers\Api\V1\Concerns\ApiHelpers;
use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Http\Controllers\Controller;
use App\Models\Event;
use App\Models\Project;
use App\Support\IssueDetail;
use Dedoc\Scramble\Attributes\Group;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;

#[Group('Events', 'An event is one error or message that an SDK sent. The retention job deletes old events. The issues stay.', weight: 3)]
class EventController extends Controller
{
    use ApiHelpers, AuthorizesProjects;

    /**
     * Get an event.
     *
     * Finds an event of the project by its event id (the UUID that the SDK
     * logs) and returns its issue with this event. The shape is the same as
     * "Get an issue".
     */
    public function show(Request $request, Project $project, string $eventId): JsonResponse
    {
        $this->ensureCanView($request, $project);

        $event = Event::query()
            ->where('project_id', $project->id)
            ->where('event_id', strtolower(str_contains($eventId, '-') ? $eventId : preg_replace('/^(.{8})(.{4})(.{4})(.{4})(.{12})$/', '$1-$2-$3-$4-$5', $eventId)))
            ->firstOrFail();

        return response()->json(['data' => IssueDetail::for($event->issue, $event)]);
    }
}
