# The health route of the ingest

The app answers `GET /healthz` on its own port (`SERVER_HOST` and `SERVER_PORT`, `127.0.0.1:8000` by default). The ingest routes and the health route are in the same process as the dashboard.

## Who gets the full JSON

Only a client on the loopback (`127.0.0.1` or `::1`) gets the full JSON. The kernel reads `X-Forwarded-For` only from a proxy on the loopback (`src/app.rs`), so a request through a local proxy gets the address of the real client.

Every other client gets only the status: `{"status":"ok"}` with `200`, or `{"status":"fail"}` with `503`. A proxy sends the client address in `X-Forwarded-For`. So a remote client gets only the status, and the counters and the version stay private. On the server, `curl http://127.0.0.1:8000/healthz` gets the full JSON.

## Status codes

| Code | Meaning |
|---|---|
| `200` | The database answers. `status` is `ok`. |
| `503` | The database does not answer. `status` is `fail`. |

A full spool does not change the status code. The ingest answers `429` to the SDKs, and `ingest.spool.full` is `true`.

A worker that waits for the schema does not change the status code either. `ingest.worker.status` is `waiting`. So `/up` and the Docker health check stay healthy during an upgrade.

## The JSON

```json
{
  "status": "ok",
  "version": "0.1.0",
  "database": { "driver": "sqlite", "status": "ok" },
  "ingest": {
    "spool": {
      "bytes": 48213,
      "max_bytes": 536870912,
      "pending_events": 12,
      "full": false
    },
    "last_minute": {
      "accepted": 1200,
      "processed": 1188,
      "dropped": 3,
      "duplicates": 2,
      "rate_limited": 5,
      "items_dropped": 40,
      "client_discarded": 0
    },
    "totals": {
      "accepted": 98000,
      "processed": 97950,
      "dropped": 38,
      "duplicates": 30,
      "rate_limited": 120,
      "items_dropped": 4100,
      "client_discarded": 7
    },
    "events_dropped_total": {
      "damaged": 0,
      "no_project": 1,
      "invalid": 4,
      "too_large": 0,
      "db_refused": 3,
      "db_unknown": 0,
      "crashed": 0,
      "duplicate": 30
    },
    "worker": {
      "status": "running",
      "lag_seconds": 0.4,
      "batches": 4211,
      "last_batch_at": "2026-12-11T10:00:01.250000Z",
      "last_error": null
    }
  }
}
```

## The fields of `ingest`

The counters start at 0 when the process starts. `last_minute` counts the last 60 seconds. `totals` counts since the start.

| Field | Type | Meaning |
|---|---|---|
| `spool.bytes` | integer | The size of the spool files on the disk, in bytes. |
| `spool.max_bytes` | integer | The spool limit (`MOTHTRAP_SPOOL_MAX_MB` × 1,048,576). The default is 512 MiB. |
| `spool.pending_events` | integer | The events in the spool that the worker did not write to the database. |
| `spool.full` | boolean | True when `bytes` is equal to or more than `max_bytes`. Then the routes answer `429`. |
| `accepted` | integer | The events that a route accepted. A route writes an event to the spool, or only counts it when its issue is over the limit for each issue. |
| `processed` | integer | The events that the worker wrote to the database, with the events that it only counted. |
| `dropped` | integer | The events that the worker did not write, for all the reasons. It is the sum of `events_dropped_total`. Each dropped event counts one time. |
| `duplicates` | integer | The events with an `event_id` that the project already has. It is the same counter as `events_dropped_total.duplicate`. `dropped` includes them. |
| `rate_limited` | integer | The requests that got `429`: a key or a project over its limit, a full spool, a project over its share of the spool, an address with too many keys that are not valid, or no free decode slot. |
| `items_dropped` | integer | The batch items that the ingest did not write to the spool: the items of an unsupported type, the refused items and the items over a rate limit. |
| `client_discarded` | integer | The sum of `quantity` in the `discarded_events` of the Sentry `client_report` items. v0.9.0 removed the Sentry routes, so the value stays `0`. |
| `events_dropped_total` | object | The dropped events since the start, for each reason. The table "The drop reasons" gives the reasons. |
| `worker.status` | string | `running`, or `waiting` while the worker waits for the schema. The section "During an upgrade" tells more. |
| `worker.lag_seconds` | number | The age of the oldest event that the worker did not write, in seconds. The value is `0` when the spool has no pending event. |
| `worker.batches` | integer | The batches that the worker wrote. One batch is one transaction. |
| `worker.last_batch_at` | string or null | The time of the last batch, RFC 3339 in UTC. |
| `worker.last_error` | string or null | The last database error of the worker. It is null after the next good batch. |

## The drop reasons

Each dropped event counts one time, under one reason. The set of reasons is fixed.

| Reason | Meaning |
|---|---|
| `damaged` | The spool record cannot be read. |
| `no_project` | The project was deleted after the ingest accepted the event. |
| `invalid` | The event is not valid JSON, it is not a JSON object, the normalization refuses it, or the worker cannot encode it. |
| `too_large` | The event stays larger than 1 MiB after the trim steps. |
| `db_refused` | The database refused the event. The cause is a value that a column cannot hold (Postgres SQLSTATE class 22, SQLite `TOOBIG` or `MISMATCH`, or a value that the driver cannot encode), or a constraint (Postgres SQLSTATE class 23, SQLite `CONSTRAINT`). The log line gives the cause in the `reason` field: `Data` or `Constraint`. |
| `db_unknown` | The database returned an unknown error for the event 5 times, or the write of the event alone did not end in time 4 times. The worker moved the event to the dead-letter folder. |
| `crashed` | The process stopped two times while the worker read this event. The worker moved the event to the dead-letter folder. |
| `duplicate` | The project already has an event with this `event_id`. |

## How the worker handles a write error

The worker writes a batch of events in one transaction. If the batch fails, the worker writes the events again, one event in each transaction. Then it can find the event that the database refuses. The worker gives each error one of three classes:

- **Unavailable.** The database does not answer, or the error can go away: a lost connection, a pool timeout, a lock, a deadlock (`40P01`), a serialization failure (`40001`), a full disk (`53100`, SQLite `FULL`), or a schema that does not match. The event stays in the spool. The worker tries again after a wait of 200 ms to 10 s.
- **Refused.** The same event gets the same error on each write. The worker drops the event, and counts it under `db_refused`.
- **Unknown.** A database error that is not in a known class. The worker tries the same event 5 times. Then it writes the spool record to the dead-letter folder and counts it under `db_unknown`.

The worker drops an event or moves it to the dead-letter folder only if the database also answers a ping within 2 seconds. If the ping fails or does not answer in time, the error is Unavailable. Thus the worker does not drop events during an outage.

The worker writes one log line for each dropped event. The line has the project id, the `event_id`, the class and the error code (SQLSTATE on Postgres). The line never has the event data or the message of the database, because the message can contain a value of the event.

If a write fails in the middle of a batch, the worker acknowledges the records before the failed event. The next read starts with the failed event, so the worker does not write the earlier events again.

### A write that does not end in time

A write to the database has a time limit of 60 seconds. If a batch does not end in time, the worker tries one half of its records, down to one record. Each batch that the worker finishes makes the limit of records one quarter larger again, up to the normal size. The events keep their order, and no event is lost or stored two times.

One event that does not end in time stays in the spool. Each next try has two times more time: 120, 240 and 480 seconds. After 4 tries, which are 15 minutes of writes, the worker moves the event to the dead-letter folder and counts it under `db_unknown`. Then the events behind it continue. You can send the event again after you find the cause.

A try does not count if the database does not answer a ping within 2 seconds. A wait for a lock is not a slow write. It ends after 30 seconds on Postgres (`lock_timeout`) and after the busy timeout on SQLite, with an Unavailable error. Thus a locked database does not make a batch smaller, and no event goes to the dead-letter folder.

On Postgres, a statement can continue on the server after the worker stops the write. The server ends it after the time limit and one quarter (`statement_timeout`), so it does not keep its locks.

The log lines are `A batch did not end in time. The worker tries a smaller batch.` and `The write of an event did not end in time. The worker tries it again with more time.`

### An event that stops the process

An event can stop the process, for example when the memory is full. The event stays in the spool, so the worker reads it again after the restart. Thus the worker writes a mark in the spool folder (the file `attempt`) while it reads and prepares the events of a batch.

No mark is on the disk while the worker waits for the database. A stop of the server during such a wait does not count against an event.

If the worker finds a mark, it reads the events of that batch one by one. If the process stops two times on the same event, the worker moves that event to the dead-letter folder. It counts the event under `crashed`, and the other events continue. The same rule applies to an event that makes the worker panic.

If the worker cannot write the file to the dead-letter folder, the event is lost. The log line then has the error of the disk and says `The worker cannot write the event to the dead-letter folder, so it dropped the event.`

### The dead-letter folder

The dead-letter folder is `dead-letter/` in the spool folder (`/data/spool/dead-letter` in the image). Each file is one spool record: one line of JSON with the project, the key, the `event_id` and the time, a newline, and the event as the SDK sent it. The name of a file starts with the time of the move, in microseconds.

The folder has a limit of 64 MiB. After each write, the worker removes the oldest files until the folder is at or below the limit. The spool limit (`spool.max_bytes`) does not include this folder. When the worker removes files, it writes one log line with the number of files. The removed events are lost.

`mothtrap doctor` shows a warning while the folder has files. The warning gives the number of events and the path.

The PII rules did not change the events in these files, so a file can contain a secret. Do not attach a file to a public report.

#### Send an event again

1. Read the log line of the event. If the database refused the event, correct the cause first.
2. If the event stopped the process, first install a Mothtrap version that corrects the fault. Without the correction, the event stops the server two more times.
3. Open a shell in the container: `docker exec -it mothtrap sh`.
4. Read the first line of the file: `head -n 1 /data/spool/dead-letter/<file>`. The value of `project_id` is the project of the event.
5. Set `file` and the server key of that project, and send the event:

```sh
file='/data/spool/dead-letter/<file>'
key='<the server key of the project>'
id=$(head -n 1 "$file" | grep -o '"event_id":"[^"]*"' | head -n 1 | cut -d '"' -f 4)
type=event
if head -n 1 "$file" | grep -q '"item":"deploy"}$'; then type=deploy; fi
{ printf '{"items":[{"type":"%s","id":"%s","data":' "$type" "$id"; tail -n +2 "$file"; printf '}]}'; } |
  curl -sS "http://127.0.0.1:${SERVER_PORT:-8080}/api/ingest/v1/batch" \
    -H "Authorization: Bearer $key" -H "Content-Type: application/json" --data-binary @-
```

6. If the answer has `"accepted":1`, delete the file.

The event keeps its `event_id`, so a second send does not make a second event. The event does not keep the name and the version of the SDK. If the event has no `timestamp`, it gets the time of the new request.

## How to read the values

- If `worker.lag_seconds` increases and `last_error` is null, the database is slower than the events. Use Postgres, or use faster hardware.
- If `last_error` is set, the worker cannot write. The events stay in the spool, and the worker tries again.
- If `spool.full` is true, the SDKs get `429` and send again later.
- If `events_dropped_total.db_refused` increases, the database refuses some events. Read the log lines of the worker for the project id, the reason and the SQLSTATE.
- If `events_dropped_total.db_unknown` increases, read the log lines of the worker and the files in the dead-letter folder. The section "The dead-letter folder" tells how to send an event again.
- If `events_dropped_total.crashed` increases, report a bug of Mothtrap. The file in the dead-letter folder has the event.

## During an upgrade

The worker writes to the database only when the `migrations` table has a row for `EXPECTED_MIGRATION` (`src/ingest/store/schema.rs`). While the row is missing, for example while a long migration runs, the app does not exit:

- The HTTP side accepts the events and writes them to the spool.
- `worker.status` is `waiting`, and `worker.lag_seconds` grows.
- The ingest checks the schema every 2 seconds. It writes this line at the start of the wait, and then one time every 30 seconds:
  `The ingest worker is waiting for the schema, the keys and the check for old events. It writes no event until they are ready.` The `reason` field tells why, for example `the database schema is not ready: the migrations table has no row for <name> (run the migrate command)`.
- When the row appears, the worker writes the events of the spool to the database. The process does not restart.

If the spool is full during the wait, the routes answer `429` with `Retry-After: 10`, and `rate_limited` counts each answer. The SDKs send the events again later. With events of 2 KiB, the default spool of 512 MiB holds about 260,000 events. At 1,000 events each second, that is about 4 minutes. If a migration runs longer and the SDKs send many events, set `MOTHTRAP_SPOOL_MAX_MB` higher before the upgrade.

An empty database has no tables. Then the key cache is empty, each key gets `403`, and the `ingest-keys` tick loads the keys again every 5 seconds. The worker also waits for the first load of the key cache. Without it, the worker does not know the projects, and it does not write or drop the events of the spool. Before its first write, the worker also looks for events that an older version wrote, and adds them to the job of the issue search. While this check fails, the worker writes nothing.

In the Docker image, the start script runs the migrations before the services start, with no time limit. While the start script runs, the image health check passes with the output `waiting: Mothtrap runs the migrations`. So a long migration does not make the container unhealthy. `docker inspect --format '{{json .State.Health}}' mothtrap` shows the output.

## The spool size lines in the log

The ingest writes one log line when the spool crosses a mark. It does not write a line for each event.

| Level | Line | When |
|---|---|---|
| `WARN` | `The spool reached 80 percent of its limit. At 100 percent the ingest answers 429. ...` | The size of the spool reaches 80 percent of `spool.max_bytes`. The `percent`, `size` and `max` fields give the values. |
| `INFO` | `The spool is below 70 percent of its limit again.` | After the warning, the size goes below 70 percent. |

The two marks are different, so a spool that stays near 80 percent writes one warning, not one line for each change. The ingest also checks the size when it starts, so a spool that is above 80 percent after a restart writes the warning again.

If you see the warning, read `worker.last_error` and `worker.status`. The worker cannot write the events as fast as they arrive, or it waits for the database or for the schema.

## The abuse limits

A browser key is public, so the ingest limits the cost of each request before it trusts the key.

| Limit | Default | Answer |
|---|---|---|
| The key check comes before the decode. The ingest checks the key in `Authorization` or in the `key` query parameter before it decodes the body. | | `403` or `401`, with no decode |
| The time for one read of a request body. A client that sends the body too slowly gets an answer and the ingest drops its bytes. | 30 seconds | `408` |
| The body of a batch, before and after decompression. | 20 MiB | `413` |
| The items of one batch. | 100 | `400` |
| The decodes that run at the same time, on the blocking threads. A request waits at most 1 second for a slot. | 2 for each CPU | `429`, `Retry-After: 1` |
| The rate limit of a project when its key and the project have no limit (`MOTHTRAP_DEFAULT_RATE_LIMIT`). `0` turns it off. | 1,000 events each minute | `429` (`::project`) |
| The requests with a key that is not valid, for each client IP address. | 60 each minute | `429` |
| The events of one client address with a browser key on the v1 route (`MOTHTRAP_BROWSER_RATE_LIMIT`). An IPv6 address counts with its /64 network. `0` turns it off. | 100 events each minute | `429` (`::key`) |
| The share of the spool of one project (`MOTHTRAP_SPOOL_PROJECT_MAX_PERCENT`). The other projects can still write. | 50 % | `429` (`10::project`) |

Before an early answer, the ingest reads the body to the end and discards it, with no decode. Then a reverse proxy in front of the app gives the status code to the SDK, not `502`.

## Test the routes in the image

`scripts/test-image.sh <image>` starts the image, sends large bodies to the app on port 8080, and checks the `401`, `403`, `413` and `429` answers. It also sends a gzip bomb with no key, and checks that `/ingest/healthz` shows only the status. It also checks the wait for the schema, the health check while the start script runs, the app key rules, and `docker stop`: the median of three stops must be less than 3 seconds, with no lost event.
