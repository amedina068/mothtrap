This server operates one self-hosted Mothtrap instance. It does not triage issues.
For issues, events and releases, use the product MCP server at `/mcp`.

Start with `get-instance-status`. When a value looks wrong, call `run-doctor`. Each
check has a `fix`. Give the `fix` to the human, or call the tool that it names.

The Rust ingest accepts the events of the Mothtrap SDKs. Call
`get-ingest-health` to read its health, the spool size and the events each minute.
`list-projects` returns the Mothtrap browser key and the hint of the server key of each project.
`create-project` makes a new project with its keys.

A destructive tool (`revoke-api-token`, `retry-failed-jobs`, `set-setting`) returns a
preview first and changes nothing. A lower `event_retention_days` in `set-setting`
deletes the older events, and nobody can get them back. A tool that makes a secret (`create-api-token`, `invite-user`)
also returns a preview first. Show the preview to the human. Call the tool again
with `confirm: true` only after the human agrees.

`create-api-token` creates product tokens only. A token expires in 90 days by default. These actions are not tools. They
stay on the command line of the server: create the owner, promote or demote a user,
revoke all tokens and delete data. A person rotates a key on the Keys page of the
project, or on the command line.