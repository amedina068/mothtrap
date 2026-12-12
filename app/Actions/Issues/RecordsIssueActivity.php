<?php

namespace App\Actions\Issues;

use App\Models\Issue;
use App\Models\IssueActivity;
use App\Models\User;

/**
 * Writes one row of the activity log of an issue. The types are the
 * constants of this trait. The dispatcher also writes `unmuted` with no
 * user when a mute ends.
 *
 * In recordActivityInOneInsert(), the rows wait in a list and go in with
 * one insert statement at the end.
 */
trait RecordsIssueActivity
{
    /** @var list<array<string, mixed>>|null */
    private ?array $pendingActivity = null;

    /**
     * Runs $callback and writes all the activity rows that it records with
     * one insert statement. Run it in a transaction: if $callback fails, no
     * row goes in.
     *
     * @template TResult
     *
     * @param  callable(): TResult  $callback
     * @return TResult
     */
    public function recordActivityInOneInsert(callable $callback): mixed
    {
        $this->pendingActivity = [];

        try {
            $result = $callback();
            $this->insertPendingActivity();

            return $result;
        } finally {
            $this->pendingActivity = null;
        }
    }

    private function insertPendingActivity(): void
    {
        if ($this->pendingActivity !== null && $this->pendingActivity !== []) {
            IssueActivity::query()->insert($this->pendingActivity);
        }
    }

    /**
     * @param  array<string, mixed>|null  $data
     */
    protected function recordActivity(Issue $issue, ?User $actor, string $type, ?array $data = null): IssueActivity
    {
        $activity = new IssueActivity([
            'issue_id' => $issue->id,
            'user_id' => $actor?->id,
            'type' => $type,
            'data' => $data,
        ]);

        if ($this->pendingActivity === null) {
            $activity->save();

            return $activity;
        }

        $activity->setCreatedAt($activity->freshTimestamp());
        $this->pendingActivity[] = $activity->getAttributes();

        return $activity;
    }
}
