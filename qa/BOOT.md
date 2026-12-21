# Boot a Mothtrap instance for QA

`qa/up.sh` boots one isolated Mothtrap instance in Docker. `qa/down.sh` removes it. The QA persona council boots one instance for each persona, so that a persona that deletes a project or locks an account does not change the run of another persona.

## Requirements

- Docker 24 or later.
- `jq` and `curl` on the host.
- About 250 MB of memory for each instance. Seven instances use about 1.5 GB.
- A free host port for each instance.

## Boot one instance

```bash
qa/up.sh qa-ux 18082 > instance.json
```

- The first argument is the name of the container. The volume gets the name `<name>-data`.
- The second argument is the host port. The app listens on `127.0.0.1:<port>`, and `APP_URL` is `http://localhost:<port>`.
- The progress goes to stderr. The instance facts go to stdout as one JSON object.
- A boot takes about 10 seconds when the image exists. The first image build takes several minutes.

If the container, the volume or the port is in use, the script stops and changes nothing.

## What the script does

1. It selects the image. The default is `mothtrap-qa:local`. If that image does not exist, the script builds it from this checkout.
2. It creates the volume and starts the container with the labels `qa.council=1` and `qa.volume=<name>-data`.
3. It waits until `/up` answers 200.
4. It runs `install`. This creates the instance owner Omar Outsider (`omar@example.com`) in the organization "Other Corp" with the project "Other API".
5. It runs `demo`. This creates the organization "Example Inc" with Ana (owner), Ben (admin), Cleo (member), the projects "Storefront" and "Checkout web", and about 30 issues.
6. It sets known passwords for Ben, Cleo and Omar.
7. It reads the Mothtrap keys of each project and prints the instance facts.

## The instance facts

```json
{
  "name": "qa-ux",
  "url": "http://localhost:18082",
  "login_url": "http://localhost:18082/login",
  "image": "mothtrap-qa:local",
  "container": "qa-ux",
  "volume": "qa-ux-data",
  "cli": "docker exec -i qa-ux mothtrap",
  "mail_log": "docker logs qa-ux",
  "accounts": {
    "owner": {"email": "ana@example.com", "password": "<password>", "organization": "Example Inc", "role": "owner"},
    "admin": {"email": "ben@example.com", "password": "<password>", "organization": "Example Inc", "role": "admin"},
    "member": {"email": "cleo@example.com", "password": "<password>", "organization": "Example Inc", "role": "member"},
    "outsider": {"email": "omar@example.com", "password": "<password>", "organization": "Other Corp", "role": "owner", "instance_owner": true}
  },
  "projects": [
    {"id": 2, "name": "Storefront", "organization": "Example Inc", "ingest_url": "http://localhost:18082/api/ingest/v1/batch", "browser_key": "mtp_<key>", "server_key_hint": "mts_<dots><last 4>", "server_key": null},
    {"id": 3, "name": "Checkout web", "organization": "Example Inc", "ingest_url": "http://localhost:18082/api/ingest/v1/batch", "browser_key": "mtp_<key>", "server_key_hint": "mts_<dots><last 4>", "server_key": null},
    {"id": 1, "name": "Other API", "organization": "Other Corp", "ingest_url": "http://localhost:18082/api/ingest/v1/batch", "browser_key": "mtp_<key>", "server_key_hint": "mts_<dots><last 4>", "server_key": "mts_<key>"}
  ],
  "ingest_url": "http://localhost:18082/api/ingest/v1/batch",
  "browser_key": "mtp_<key>"
}
```

The passwords are fixed test values in `qa/up.sh`. They work only on a local council instance. The real JSON also gives the slug and the Mothtrap URL (`mothtrap_url`) of each project.

The keys are the keys of the ingest protocol v1 (`docs/ingest-v1.md`). The top-level `ingest_url` and `browser_key` are the values of "Storefront". Each project has its browser key in full. The database keeps only the digest of a server key, so a demo project gives only `server_key_hint`. `install` shows the full server key of "Other API" one time, and the JSON keeps it in `server_key`. To get a server key for a demo project, rotate the server key on the Keys page of the project.

## Options

| Variable | Effect |
| --- | --- |
| `QA_IMAGE=<image>` | Run another image, for example `ghcr.io/amedina068/mothtrap:0.5.0`. |
| `QA_SOURCE=<checkout>` | Build the image from another checkout, for example a fix worktree. The image gets the tag `mothtrap-qa:<name>`. |
| `QA_EMPTY=1` | Do not seed. The instance has no user. The JSON gives `setup_url` to test the first setup page. |
| `QA_BOOT_TIMEOUT=<seconds>` | The time to wait for `/up`. The default is 300. |

To re-test a fix, boot an instance from the fix worktree:

```bash
QA_SOURCE=~/Projects/mothtrap-wt-fix-s01 qa/up.sh qa-retest-s01 18101 > instance.json
```

## Remove instances

```bash
qa/down.sh qa-ux      # one instance and its volume
qa/down.sh --all      # every container and volume with the label qa.council=1
```

`qa/down.sh` refuses a container or a volume that does not have the label `qa.council=1`.

## Known problem: demo fixtures

`demo` reads the files in `tests/fixtures/events/`. The `.dockerignore` file keeps `tests/` out of the image, so the demo command fails in every container, also in the published `0.1.0` image. Until the image ships the fixtures, `qa/up.sh` copies them from the checkout into the container before it runs the demo.
