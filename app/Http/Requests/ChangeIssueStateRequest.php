<?php

namespace App\Http\Requests;

use App\Http\Controllers\Concerns\AuthorizesProjects;
use App\Models\Issue;
use App\Support\IssueStateChange;
use Illuminate\Foundation\Http\FormRequest;

/**
 * A change of the state of one issue. An issue that the user cannot see
 * answers 404 before validation, so the answer does not show that the
 * issue exists. The action checks the `update` ability.
 */
class ChangeIssueStateRequest extends FormRequest
{
    use AuthorizesProjects;

    public function authorize(): bool
    {
        $issue = $this->route('issue');

        abort_unless($issue instanceof Issue, 404);
        $this->ensureCanView($this, $issue);

        return true;
    }

    /**
     * @return array<string, list<mixed>>
     */
    public function rules(): array
    {
        return IssueStateChange::rules();
    }

    /**
     * The messages name each field as the client sends it, for example
     * `in_release`. The MCP tools use the same names, so the three entry
     * points give the same messages.
     *
     * @return array<string, string>
     */
    public function attributes(): array
    {
        $fields = array_keys(IssueStateChange::rules());

        return array_combine($fields, $fields);
    }

    public function change(): IssueStateChange
    {
        return IssueStateChange::from($this->validated());
    }
}
