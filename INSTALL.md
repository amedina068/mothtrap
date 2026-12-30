# Install Mothtrap: instructions for an AI agent

You are an AI agent with a shell on a Linux server. Do the steps in this order. Each step gives the command, the expected result and the action for a failure.

## Rules

- Two binaries have the name `mothtrap`. This guide runs the server binary in the container: `docker exec mothtrap mothtrap <command>`. The client CLI runs on the computer of the human. See [Server commands (in the container)](#server-commands-in-the-container) and [Client CLI (on your computer)](#client-cli-on-your-computer).
- Run each Mothtrap command with `--json --no-interaction`.
- With `--json`, stdout holds exactly one JSON object. Messages go to stderr. Parse stdout only.
- The JSON object has this shape: `{"ok":true,"command":"status","schema":1,"data":{},"errors":[]}`.
- Each item in `errors` has `code`, `message` and `fix`. If `ok` is `false`, read `fix` first.
- Exit codes: `0` success or no change, `1` a check or an action failed, `2` bad input, `3` conflict.
- Never delete the data volume (`mothtrap`, or `rustybar` for an install of v0.4.0 or older). It holds the database, the event spool and `APP_KEY`.
- Never edit files in the container. Use environment variables and Mothtrap commands.
- Never print the API token in a public place. Give the token only to the human.
- The browser key (`mtp_`) of a project is less sensitive than the API token, because a browser app shows it to each visitor. Do not put it in a public repository.
- If a command fails two times with the same error, stop. Tell the human the `message` and the `fix`.

## 1. Ask the human

Ask for these values in one message. Do not guess them.

| Value | Example | Note |
|---|---|---|
| Domain | `errors.example.com` | Empty means `localhost`. |
| Owner name | `Ada Lovelace` | |
| Owner email | `ada@example.com` | |
| First project | `Backend` | The app that sends the first errors. Default: `My first project`. |

If the domain is not `localhost`, tell the human to add a DNS A record for the domain to the IP address of the server.

## 2. Check the server

```bash
uname -m
docker info --format '{{.ServerVersion}}'
```

- `uname -m` must print `x86_64` or `aarch64`. If not, stop. The image supports only amd64 and arm64.
- If `docker` is not found, ask the human for approval. Then install Docker with `curl -fsSL https://get.docker.com | sh`.
- If `docker info` prints `permission denied`, run the next commands with `sudo`.
- If `docker info` cannot connect to the daemon, run `sudo systemctl start docker`.

If the domain is not `localhost`, find the process on ports 80 and 443:

```bash
sudo ss -ltnp '( sport = :80 or sport = :443 )'
```

- If the output is empty, use domain mode in step 3.
- If the output shows `nginx`, `apache2`, `httpd` or `caddy`, the server already has a web server. Use proxy mode in step 3 with that server. Tell the human. Do not stop the web server.
- If the output shows another process, for example `docker-proxy`, `haproxy` or `traefik`, stop. Ask the human which web server sends the traffic of the domain, and if it can send the traffic to `127.0.0.1:<port>`. If the human names nginx, Apache or Caddy on this host, use `--proxy=<server>` in step 3. With `--non-interactive` and no `--proxy`, the installer stops for such a process.
- If `sudo` is not available, run `ss -ltn` and `pgrep -a 'nginx|apache2|httpd|caddy'`. `pgrep` also shows the web servers in containers, so ask the human before you use its result. The installer ignores the processes of containers.

Then read the size of the server:

```bash
nproc
free -m
df -h /var/lib/docker
```

Compare the values with the table in [Server size](#server-size). If the server is smaller than the row for the expected volume, tell the human. Do not stop the install.

## 3. Start the container

For a domain:

```bash
curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh \
  | APP_DOMAIN=errors.example.com bash -s -- --non-interactive
```

For localhost:

```bash
curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh \
  | bash -s -- --non-interactive
```

For a domain on a server with nginx, Apache or Caddy (proxy mode). Use `--proxy=apache` or `--proxy=caddy` for the server of step 2:

```bash
curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh \
  | APP_DOMAIN=errors.example.com bash -s -- --non-interactive --proxy=nginx
```

- Exit code `0`: the app answers on `/up`. Go to step 4. In proxy mode, first do [Install the proxy config](#install-the-proxy-config).
- Exit code `1`: stderr has an `Error:` line and a `Fix:` line. Do the fix, then run the command again.
- The installer writes a log with mode 600 to `~/.local/state/mothtrap/` and prints its path in the `Log:` line. Read it if the `Fix:` line is not enough. The log never holds the setup URL.
- In localhost mode and in proxy mode, the container listens on `127.0.0.1` of the server only, on the port of `MOTHTRAP_HTTP_PORT` (default `8080`). If that port is in use, the installer takes the next free port and prints it. In domain mode, it listens on the ports 80 and 443 of all interfaces. Inside the container, the app always listens on port 8080.
- In domain mode with no `--proxy`, if port 80 or 443 is in use by nginx, Apache or Caddy, the installer switches to proxy mode and prints a warning line. For another process, it stops with an `Error:` line. An explicit `--proxy=<server>` or `MOTHTRAP_PROXY` always wins over the detection.
- An upgrade in proxy mode keeps the port of the old container. If the installer prints `The port changed`, install the new config of the web server again.
- To see each command before it runs, add `--dry-run`. In proxy mode, the dry run also prints the proxy config.

You can run the installer again. It replaces the container and keeps the volume.

To pin the version, the port or the names, set these variables before `bash`. `install.sh --help` lists them all.

| Variable | Default | Use |
|---|---|---|
| `MOTHTRAP_VERSION` | `latest` | The image tag. Set an exact version, for example `0.15.1`, so that a second run does not upgrade. |
| `MOTHTRAP_HTTP_PORT` | `8080` | The first host port to try in localhost mode and in proxy mode. |
| `MOTHTRAP_PROXY` | none | Proxy mode: `nginx`, `apache`, `caddy` or `auto`. It needs a domain. The option `--proxy=<server>` does the same. |
| `MOTHTRAP_CONTAINER` | `mothtrap` | The container name. In the next steps, replace `mothtrap` after `docker exec` with this name. |
| `MOTHTRAP_VOLUME` | `mothtrap` | The volume of `/data`. It holds the database, the event spool and the app key. When only the volume `rustybar` of an install of v0.4.0 or older exists, the installer keeps it. |
| `MOTHTRAP_NETWORK` | none | A Docker network that the container joins, for example the network of a mail container or a webhook receiver. The network must exist. Each run makes a new container, so set it on each run. The option `--network=<name>` does the same. |

Before v0.5.0, these variables started with `RUSTYBAR_`. The old names work until v1.0.0. The installer shows a warning for each old name.

For example, a second instance on port 8090:

```bash
curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh \
  | MOTHTRAP_VERSION=0.15.1 MOTHTRAP_HTTP_PORT=8090 MOTHTRAP_CONTAINER=mothtrap-test MOTHTRAP_VOLUME=mothtrap-test \
    bash -s -- --non-interactive
```

Use the same values each time that you run the installer for that instance. Another `MOTHTRAP_VOLUME` starts an empty instance.

### Install the proxy config

In proxy mode, the installer sets `APP_URL=https://<domain>` and `TRUSTED_PROXIES` (the gateway of the Docker network). It writes the config of the web server to `./mothtrap-<server>.conf`, or to the home folder if the current folder is not writable. Its last lines are the commands that install the config. [README.md, "Behind nginx, Apache or Caddy"](README.md#behind-nginx-apache-or-caddy) has the same configs and commands.

1. Show the human the config file and the commands of the installer.
2. Ask the human for approval. The commands add one site to the web server and reload it. They change no other site.
3. After the approval, run the commands one at a time, in the order of the installer. Use the commands for the system of the server: Debian and Ubuntu, or RHEL, Rocky Linux, AlmaLinux and Fedora.
4. If the config test fails (`nginx -t`, `apache2ctl configtest`, `apachectl configtest` or `caddy validate`), stop. Do not reload the web server. Remove the file that you copied, and tell the human the error.
5. Get the TLS certificate before the human opens the setup URL. Mothtrap needs https: the session cookie is `Secure`, so a login over http does not stay. For nginx and Apache, run the `certbot` command of the installer. Caddy gets the certificate by itself.
6. Run `curl -sS -o /dev/null -w '%{http_code}' https://errors.example.com/up`. It must print `200`.
7. Run `curl -sS -o /dev/null https://errors.example.com/login`. Then run `docker exec mothtrap mothtrap doctor --json --no-interaction`. The `trusted_proxies` check must be `ok`.

certbot needs these items. If one is missing, tell the human:

- The DNS record of step 1, and port 80 open to the internet.
- `server_name` (nginx) or `ServerName` (Apache) is the domain. The config of the installer sets it.
- The certbot plugin. On Debian and Ubuntu, ask the human for approval, then run `sudo apt install certbot python3-certbot-nginx` (or `python3-certbot-apache`). On RHEL, the packages are in EPEL, and Apache also needs `mod_ssl`.
- If certbot cannot find the server block, run `sudo nginx -T` or `sudo apache2ctl -S`. The Mothtrap site must be in the output.

If the check of step 6 fails:

- `502`: the container stopped, or the port in the config is not the port of the installer. Run `docker port mothtrap`. On RHEL, run `sudo setsebool -P httpd_can_network_connect 1`. For Apache on RHEL, `Permission denied` in `/var/log/httpd/error_log` means SELinux.
- `400` with `This address is not set up`: the web server does not send the `Host` header of the domain. Use the config of the installer with no change.
- `413` with an HTML page on an upload: the body limit of the web server is less than 50 MiB. Mothtrap answers `413` with JSON.
- Do not use `curl http://127.0.0.1:<port>` for this check. It does not go through the web server. With v0.11.0 and older images, it also makes the `trusted_proxies` check warn for one day.

[README.md, "Behind nginx, Apache or Caddy"](README.md#behind-nginx-apache-or-caddy) has the notes for each web server, for example a Caddy site that exists, IPv6 off for nginx, and a CDN in front of the web server.

### App variables

The app reads these variables. To set one, put it in the file of the installer option `--env-file`, or in `.env` of the Compose stack. Then run the installer again, or start the stack again.

| Variable | Default | Use |
|---|---|---|
| `MOTHTRAP_ISSUE_PREFIX` | `MOTH` | The prefix of the short issue id, for example `MOTH-48213`. Use 2 to 10 capital letters or digits that start with a letter. A value that is not valid stops the start of the app. |
| `MOTHTRAP_SOURCE_MAP_DIR` | `storage/app/source-maps` | The folder of the uploaded source maps. A relative path starts at the app folder. In the Docker image, this folder is in the `/data` volume. |
| `MOTHTRAP_SOURCE_MAP_PROJECT_MB` | `1024` | The most megabytes of source maps that one project can hold. An upload with no release first removes old maps with no release. An upload that does not fit gets `422`. |
| `MOTHTRAP_SOURCE_MAP_CACHE_MB` | `256` | The most megabytes of parsed source maps that the ingest worker keeps in memory. A parsed map uses about 3 times its file size. |
| `MOTHTRAP_BROWSER_RATE_LIMIT` | `100` | The events of one client address each minute with a browser key. `0` turns the limit off. |
| `OIDC_ISSUER`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET` | None | The three variables turn on the login with an identity provider. [docs/sso.md](docs/sso.md) has the steps for each provider. |
| `OIDC_ALLOWED_DOMAINS` | None | The email domains whose users get an account at the first login with the identity provider, for example `example.com,example.org`. |

A change of `MOTHTRAP_ISSUE_PREFIX` changes the short id of each issue. Commit messages with the old prefix then resolve nothing.

### A public URL for the GitHub webhook

GitHub sends the webhook of the GitHub App to `APP_URL/api/integrations/github/webhook`. Only the webhook needs a public URL. Code links, suspect commits, tickets and the deploy scan need only outbound `https` calls to GitHub.

- Use domain mode (`APP_DOMAIN`) or proxy mode (`--proxy`), so that `APP_URL` is a public `https` address.
- If `APP_URL` is `localhost` or a private address, the GitHub App gets no webhook. Then resolve by commit uses deploys only.
- If a firewall is in front of the server, allow `POST` requests from the GitHub `hooks` addresses (`https://api.github.com/meta`) to `/api/integrations/github/webhook`.
- If you change `APP_URL` after the owner created the GitHub App, set the new webhook URL in the settings of the app on GitHub, and select **Active**.

[docs/integrations/github.md](docs/integrations/github.md) has the setup of the GitHub App.

### Upgrade from v0.4.0 or older

v0.5.0 renamed rustybar to Mothtrap. The image is now `ghcr.io/amedina068/mothtrap`, and the command in the container is `mothtrap`. The data does not move.

- Run the installer again. When no variable names the container or the volume, it finds the container `rustybar` and the volume `rustybar` of the old install. It keeps the old volume and replaces the old container with the container `mothtrap`.
- If you start the container yourself, change only the image name. Keep the old volume: `-v rustybar:/data`.
- Run each command as `docker exec mothtrap mothtrap <command>`.
- The MCP servers are now `mothtrap` and `mothtrap-admin`. Run `docker exec mothtrap mothtrap mcp:connect` again, and replace the old MCP config.
- Each user logs in one more time, because the session cookie has a new name.

### Upgrade from v0.2.0

v0.2.0 is the last PHP image. The new image is one Rust binary. It uses the same volume, the same app key file and the same variables. To upgrade, run the installer again, or run `docker pull` and start a new container with the same volume. With Compose, run `docker compose pull` (or `docker compose up -d --build`).

- The first start runs the new migrations. During the migrations, the health check prints `waiting: Mothtrap runs the migrations`.
- Never start the new image with an empty or a new volume on a database with data. The app key is in the volume. With no key, the container stops with the message `The database has data, but Mothtrap has no app key.` Restore the volume or set `APP_KEY`.
- `CACHE_STORE=file` is not supported. The image uses `database` and prints one warning line. Remove `CACHE_STORE` from your settings.
- In the container, run each command as `mothtrap <command>`. For example: `docker exec mothtrap mothtrap setup-url`.
- Breaking (v0.3.1): the commands have no `rustybar:` prefix. For example, the setup URL command is `setup-url`. An old name gets an unknown command error. The v0.3.1 section of `CHANGELOG.md` has the table of old and new names.
- Breaking: the image has no `php` command. Change the MCP config command from `php artisan mcp:start rustybar-admin` to `mothtrap mcp:start mothtrap-admin`. Run `docker exec mothtrap mothtrap mcp:connect` to print the new config.
- `RUSTYBAR_INGEST`, `RUSTYBAR_INGEST_ADDR` and `RUSTYBAR_INGEST_HEALTH_URL` of v0.2.0 have no effect. The app serves the ingest and `/healthz` on port 8080.

### Postgres mode (only if the human asks for it)

The default database is SQLite. Use Postgres 17 only if the human asks for it. Mothtrap does not support MySQL. Do these steps instead of the installer:

```bash
git clone https://github.com/amedina068/mothtrap.git
cd mothtrap
cat > .env <<EOF
COMPOSE_PROFILES=postgres
DB_CONNECTION=pgsql
DB_DATABASE=rustybar
DB_USERNAME=rustybar
DB_PASSWORD=$(openssl rand -hex 24)
EOF
```

- Do not copy `.env.example` to `.env`. That file is for development. It sets `APP_ENV=local` and `APP_DEBUG=true`.
- The Compose stack listens on `127.0.0.1:8080` with no HTTPS. `APP_PORT` in `.env` changes the port. For a domain, tell the human to put a reverse proxy with TLS in front of it.
- Start the stack with `docker compose up -d --build`.
- Run `docker compose ps` every 10 seconds. Continue when the `web` service shows `healthy`.
- If `web` is not `healthy` after 5 minutes, run `docker compose logs --tail 50 web`. Report the last error line.
- In the next steps, replace `docker exec mothtrap` with `docker compose exec -T web`. Run it in the `mothtrap` folder. The stack also names the container `mothtrap` (`MOTHTRAP_CONTAINER`), so `docker exec mothtrap` works too.
- Never run `docker compose down -v`. It deletes the database volume.

## 4. Create the owner and an API token

```bash
docker exec mothtrap mothtrap install \
  --name="Ada Lovelace" --email=ada@example.com --project=Backend \
  --with-token=agent --json --no-interaction
```

Read these fields from `data`:

| Field | Use |
|---|---|
| `status` | `created` for a new owner. `exists` if the instance has an owner. Both exit with `0`. |
| `login_url` | A one-time login link for the human. It works for 15 minutes. If the owner has two-factor authentication on, the link asks for the two-factor code. |
| `app_url` | The URL of the dashboard. |
| `project.mothtrap.url` | The URL for the Mothtrap SDKs (`MOTHTRAP_URL`). It is the `app_url`. |
| `project.mothtrap.server_key` | The server key of the first project (`mts_...`). It is a secret for the back end of the app (`MOTHTRAP_KEY`). The command shows it one time, when it creates the owner. The database holds only its digest. If `status` is `exists`, the value is `null`: rotate the key on the Keys page to get a new one. |
| `project.mothtrap.server_key_hint` | The hint of the server key: `mts_`, dots and its last 4 characters. It is not a secret. |
| `project.mothtrap.browser_key` | The browser key of the first project (`mtp_...`). It is public and goes into the front end. |
| `token.value` | The API token for the MCP server and the REST API. |
| `connect.env` | The `export MOTHTRAP_TOKEN=...` line. It holds the token. |
| `connect.claude` | The `claude mcp add` command. It reads the token from `MOTHTRAP_TOKEN`. |
| `connect.codex` | The `codex mcp add` command. Codex reads the token from `MOTHTRAP_CODEX_TOKEN` at each start. |
| `connect.codex_env` | The command that sets `MOTHTRAP_CODEX_TOKEN` and adds it to `~/.zshrc` or `~/.bashrc`. |

- If `status` is `exists`, the command makes no new owner. It returns a new `login_url`. With `--with-token`, it makes a new token for the existing owner.
- If the exit code is `3` with the error code `users_without_owner`, the instance has users but no owner. Tell the human the `fix`.
- The token of `--with-token` can do everything that a product token can do. It can also change the projects and write the releases. For an agent that only reads the errors and changes the issues, make a smaller token (see step 7).
- The command needs no password. After the first login, the owner sets a password in the settings.

## 5. Check the instance

```bash
docker exec mothtrap mothtrap doctor --json --no-interaction
```

`data.checks` is a list. Each check has `id`, `status`, `message` and `fix`. `status` is `ok`, `warn` or `fail`.

1. If a check has `fail`, run `docker exec mothtrap mothtrap doctor --fix --json --no-interaction` one time. This applies only safe fixes.
2. Run `docker exec mothtrap mothtrap doctor --json --no-interaction` again.
3. If a check still has `fail`, tell the human its `message` and its `fix`.
4. Tell the human about each `warn`. A `warn` does not stop the install.

On a new instance, the `mail` check is `ok`, and its message says that the server sends no email. If an active channel sends email, the check is `warn` until the human sets a mailer: Amazon SES or Resend. The message or the `fix` names the variables. In the first 2 minutes after the start, `queue_heartbeat` and `scheduler_heartbeat` are `ok` with the text that the server started a short time ago.

For a short summary of the instance, run `docker exec mothtrap mothtrap status --json --no-interaction`.

## 6. Send a test event

Send one test event to the first project with the ingest protocol v1. Use `project.mothtrap.url` and `project.mothtrap.server_key` from step 4. Replace `mts_...` with the server key.

```bash
curl -sS -X POST 'https://errors.example.com/api/ingest/v1/batch' \
  -H 'Authorization: Bearer mts_...' \
  -H 'Content-Type: application/json' \
  -d '{"sdk":{"name":"curl","version":"1"},"items":[{"type":"event","data":{"level":"error","message":{"formatted":"Mothtrap test event"}}}]}'
```

- The answer is `202` with a JSON object that has `"accepted":1` and `project_id`.
- If the answer is `401` or `403`, the key is not correct. Use the server key of step 4.
- If `server_key` is `null` (the instance had an owner), rotate the server key on the **Keys** page of the project.
- If the answer is `429`, wait for the seconds in the `Retry-After` header. Then send again.
- After 5 seconds, the event shows on the first-run page of the project: `<app_url>/projects/<project_id>/first-event`.

## 7. Connect the MCP server

Run these commands on the computer where the agent runs, not in the container. First run the `connect.env` line. Then run the `connect.claude` line. For Codex, run `connect.codex_env`. Then run `connect.codex`.

```bash
export MOTHTRAP_TOKEN='<token>'
claude mcp add --scope user --transport http mothtrap https://errors.example.com/mcp \
  --header "Authorization: Bearer ${MOTHTRAP_TOKEN}"
```

One connection opens all the projects of the user of the token. A new project appears with no change. `--scope user` adds the server for all the folders of the person. Without it, Claude Code adds the server only for the current folder.

- Claude Code stores the real token in `~/.claude.json`. It does not need the variable later. If Claude Code says that `mothtrap` already exists, run `claude mcp remove --scope user mothtrap` first.
- Codex stores only the name `MOTHTRAP_CODEX_TOKEN` and reads the token at each start. The `connect.codex_env` command adds the token to `~/.zshrc` (zsh) or `~/.bashrc` (bash), so the token stays after the terminal closes.
- Do not put the token of an agent in `MOTHTRAP_TOKEN` in these files. There it replaces the login of the client CLI and of the build plugins, and then the upload of source maps fails.

To show the command again, or to make a new token:

```bash
docker exec mothtrap mothtrap mcp:connect --client=claude --json
docker exec mothtrap mothtrap mcp:connect --client=claude --token=new --json
```

`--client` also accepts `codex`, `cursor` and `json`.

CAUTION: Do not give an agent more abilities than it needs. Any person can send an event with the browser key of a project, so an error text can hold instructions for the agent.

- `--token=new` makes a token for an agent. It has the abilities `issues:read`, `issues:write`, `projects:read` and `releases:read`.
- The token of step 4 has all the abilities but `issues:delete`, so it can also change a project and write a release. After the setup, replace it with the smaller token. Then revoke it with `docker exec mothtrap mothtrap token:revoke <id>`.
- For an agent that only reads, run `docker exec mothtrap mothtrap token:create --name=agent --abilities=issues:read,projects:read,releases:read --json`.

A person can do this step in the dashboard, with no shell on the server. The page is **Account**, then **AI agents (MCP)** (`<app_url>/settings/agents`). It makes the token, shows the commands, and shows when the agent connects.

To test the connection, call the `list-issues` tool. After step 6, the list has the test event.

### The instance-admin MCP server

A second MCP server operates the instance: status, doctor, users, tokens, projects, the queue and the health of the ingest. It runs over SSH and `docker exec`, with no token and no open port:

```bash
claude --strict-mcp-config --mcp-config '{"mcpServers":{"mothtrap-admin":{"command":"ssh","args":["<host>","docker exec -i mothtrap mothtrap mcp:start mothtrap-admin"]}}}'
```

This command starts a Claude Code session with only the admin server. The first `mothtrap` after `docker exec -i` is the container name. The installer and the Compose files set it in `MOTHTRAP_CONTAINER` (default `mothtrap`). `mothtrap mcp:connect` prints this command with the name of the container.

A destructive tool returns a preview first. It changes data only after a second call with `confirm: true`. To create the owner, promote a user or delete data, use the command line. To rotate a key, use the **Keys** page of the project or the command line.

Keep the two MCP servers apart:

- By default, the HTTP route `/mcp/admin` is off. Do not set `MCP_ADMIN_ENABLED=true`. Use the SSH command above.
- Do not use `mothtrap-admin` in a session that has `mothtrap`. Any person can send an error with a public browser key, and its text can ask the agent to use an admin tool. With `--scope user`, `mothtrap` is in each session of Claude Code. The options `--strict-mcp-config` and `--mcp-config` of the command above keep it out of the admin session. The product server returns event text from the apps that send errors. That text can hold instructions for the agent (prompt injection). In a session with the admin tools, such text can ask the agent to change users or tokens.

## 8. Report to the human

Give the human these items:

- The app URL: `https://<domain>`, or `http://localhost:<port>`. The port is `MOTHTRAP_HTTP_PORT`, `8080` by default.
- In proxy mode: the web server, the path of the config file and the port of the container on `127.0.0.1`.
- The `login_url` from step 4. It works one time, for 15 minutes.
- The Mothtrap URL, the server key and the browser key of the first project.
- The next step: "Log in. The first-run page shows the SDK snippets for your app. To add people, open Members and copy an invitation link."
- The `connect.env` and `connect.claude` lines, if the human runs the agent on another computer.
- The `MOTHTRAP_URL` and `MOTHTRAP_TOKEN` lines of the client CLI, if the human wants to use it (see [Client CLI (on your computer)](#client-cli-on-your-computer)).
- The results of step 5 that are not `ok`.
- This warning: "Back up the `mothtrap` volume. It holds the database and `APP_KEY`."

## Server commands (in the container)

The server binary `mothtrap` is in the image. Run each server command in the container with `docker exec`:

```bash
docker exec mothtrap mothtrap status --json --no-interaction
docker exec mothtrap mothtrap token:create --name=ci --abilities=releases:write --json --no-interaction
docker exec mothtrap mothtrap list
```

- The first `mothtrap` is the container name (`MOTHTRAP_CONTAINER`, `mothtrap` by default). The second `mothtrap` is the binary.
- With Docker Compose, run `docker compose exec -T web mothtrap <command>` in the `mothtrap` folder.
- The server commands manage the instance: `install`, `doctor`, `status`, `setup-url`, `token:create`, `token:list`, `token:revoke`, `user:list`, `user:password`, `user:sso`, `project:create`, `project:list`, `project:keys`, `mcp:connect` and `mcp:start`. `docker exec mothtrap mothtrap list` prints all of them.

## Client CLI (on your computer)

The client CLI is a second binary with the name `mothtrap`. It runs on the computer of the human or in CI, not in the container. It calls the REST API of the instance with an API token. It does not do the work of the server commands.

The client CLI needs Mothtrap v0.7.0 or later. The device login, the project slugs and short ids in paths, and `issues assign --to <email>` need Mothtrap v0.8.0 or later. The README of [amedina068/mothtrap-cli](https://github.com/amedina068/mothtrap-cli) lists each install method.

1. Install the client CLI on the computer of the human.

   On Linux or macOS:

   ```bash
   curl --proto '=https' --tlsv1.2 -LsSf https://github.com/amedina068/mothtrap-cli/releases/latest/download/mothtrap-cli-installer.sh | sh
   ```

   On Windows (PowerShell):

   ```powershell
   powershell -ExecutionPolicy Bypass -c "irm https://github.com/amedina068/mothtrap-cli/releases/latest/download/mothtrap-cli-installer.ps1 | iex"
   ```

   The installers put `mothtrap` in `~/.cargo/bin`. To install it with npm, run `npm install --global @mothtrap/cli`. Homebrew and crates.io (`cargo install` and `cargo binstall`) are not available yet.

2. Log in. On Mothtrap v0.8.0 or later, `mothtrap auth login --url <url>` runs the device login in a terminal. The CLI shows a code and the page `<app_url>/device`. The human approves the login on that page. The CLI stores the URL and the token in the user config file:

   ```bash
   mothtrap auth login --url https://errors.example.com
   ```

   With no terminal, add `--device` to start the device login.

   In CI, with no browser, or on Mothtrap v0.7.0, log in with an API token. Use `token.value` of step 4, or the **API tokens** page (`<app_url>/settings/tokens`). `mothtrap auth login --with-token` reads the token from the standard input, checks it with the server and stores it with the URL in the user config file:

   ```bash
   export MOTHTRAP_TOKEN='<token>'
   echo "$MOTHTRAP_TOKEN" | mothtrap auth login --url https://errors.example.com --with-token
   ```

   Without a login, the client CLI reads the URL of the instance and the token from the environment:

   ```bash
   export MOTHTRAP_URL=https://errors.example.com
   export MOTHTRAP_TOKEN='<token>'
   ```

3. Install the agent skills of the CLI:

   ```bash
   mothtrap skills install
   ```

4. Check the setup on the computer of the human. `mothtrap doctor` checks the config file, the server, the token, the abilities, the project and the agent skills:

   ```bash
   mothtrap auth status
   mothtrap doctor
   ```

5. Run a client command:

   ```bash
   mothtrap projects list
   mothtrap issues list --project backend
   mothtrap issues show MOTH-123
   mothtrap issues resolve MOTH-123 --in-release 1.4.2
   mothtrap sourcemaps upload public/build/assets --release "$(git rev-parse HEAD)" --project backend
   mothtrap deploys new --release "$(git rev-parse HEAD)" --env production --project backend
   mothtrap commands --json
   ```

6. Connect the MCP server:

   ```bash
   mothtrap mcp connect --client claude
   ```

   `mothtrap mcp connect` prints the config. Add `--write` to apply it. The config holds only the name of a variable, never the token. In Claude Code, the CLI v0.3.0 or later adds the server for all your folders. An older version adds it only for the current folder.

`mothtrap doctor` of the client CLI checks the computer of the human. It is not the `doctor` server command.

If you type a server command on the client CLI, for example `token:create`, the client prints the `docker exec` line and exits `2`.

## Server size

The load tests of [docs/benchmarks.md](docs/benchmarks.md) give these sizes. Each peak in the table is about half of the measured limit of that size. The peak for 1 vCPU is lower, because 1 vCPU has no reserve when other work uses the CPU. The disk column is for the default retention of 90 days.

| Events each month | Peak events each second | CPU and memory | Database | Disk |
|---|---|---|---|---|
| Up to 1 million | 100 | 1 vCPU, 1 GB | SQLite | 15 GB |
| Up to 10 million | 400 | 2 vCPU, 2 GB | SQLite | 150 GB |
| Up to 30 million | 400 | 4 vCPU, 4 GB | SQLite, or Postgres on its own server | 450 GB |

- One worker writes the events to the database, one batch at a time. This worker sets the limit of one instance: about 700 events each second on SQLite and about 650 on Postgres. More CPUs do not increase this limit much. The test computer has a slow disk, so a faster disk gives a higher limit.
- More than 400 events each second for a long time is more than the tested sizes can hold with a safety margin. Lower the volume first: set a rate limit for each project, and set a sample rate in the SDKs.
- The ingest keeps a burst in the spool on disk and writes it later. In the tests, a burst of 5,000 events in 10 s got no `429`. When the spool share of a project is full, the ingest answers `429` with `Retry-After`. Then the SDKs send no events until that time is over.
- Other work on the same host lowers the limit. In a test of an older image on a busy host, 1 vCPU wrote only 220 events each second. On a shared VPS, use the next larger size.
- A new project accepts 1,000 events each minute (about 17 each second). To accept more, change the rate limit in **Advanced** on the settings page of the project.
- After 100 events of one issue in one minute, Mothtrap counts the next events of that issue but does not store their details. These events do not use the rate limit of the project. To change the limit, open **Advanced** on the settings page of the project. Keep this limit lower than the rate limit, because a loop can otherwise use the full rate limit. An empty field turns the limit off.
- When the server refuses or drops events, the issue list of the project shows the count of the last 24 hours, the time of the last one, the reason and the next action.
- One client address can send 100 events each minute with a browser key (`mtp_`). A browser key is public, so this limit stops one client before it uses the limit of the whole project. An IPv6 address counts with its /64 network. To change the limit, set `MOTHTRAP_BROWSER_RATE_LIMIT` in the file of the installer option `--env-file`, or in `.env` of the Compose stack. `0` turns the limit off.
- If a reverse proxy on the host sends the requests to Mothtrap, set `TRUSTED_PROXIES`. Without it, all clients have the address of the proxy, and they share the limit of one client address. `mothtrap doctor` warns about this case.
- The app container used less than 450 MB of memory in all tests. With the 1 GB limit, it used less than 300 MB.
- The smallest tested size is one container with 1 vCPU and 1 GB of memory, with no swap.
- The image of v0.12.0 uses about 166 MB of disk. The download is 46 MB.

### Disk

Use this formula for the disk of the database:

```text
disk = bytes for each event × events in the retention period × 1.5
```

- In the tests, one event used about 2.6 KB in SQLite and in Postgres. The test events were large (23 KB of JSON each, with stack traces of up to 70 frames), so use 3 KB if you do not know your own value.
- The factor 1.5 is for the write-ahead log (WAL), the free space after the retention job, and the spool. The spool can use up to 512 MiB (`MOTHTRAP_SPOOL_MAX_MB`).
- Postgres also keeps up to 1 GB of WAL with its default settings.
- For example, 1 million events each month with 90 days of retention: 3 KB × 3 million × 1.5 = 13.5 GB.

To find your own value on SQLite, divide the size of the database file by the count of events:

```bash
docker exec mothtrap du -b /data/database.sqlite
docker exec mothtrap sqlite3 /data/database.sqlite "SELECT count(*) FROM events"
```

### Retention

Each project keeps its events for 90 days by default (`event_retention_days`). The retention job runs each day at 03:15 UTC and removes the older events. The issues and their counters stay.

To use less disk, lower the retention of a project:

1. Open the settings page of the project, then **Advanced**.
2. Set **Event retention (days)** to a value from 1 to 3650.
3. Click **Save the advanced settings**.

The REST API does the same: `PATCH /api/v1/projects/<id>` with `{"event_retention_days": 30}`. With 30 days, the database holds about one third of the events of 90 days. Use 30 days in the disk formula.

The SQLite file does not get smaller after the retention job. SQLite uses the free space again for new events. Thus the disk use stays at its highest value.

### SQLite or Postgres

SQLite is the default. Use it unless one of these conditions applies:

- You already operate Postgres, with its backups and its monitoring.
- You must back up the database while the app runs. The SQLite backup of the README stops the container. `pg_dump` does not stop the app.
- The database must be on another server than the app, for example a managed Postgres.

Postgres does not increase the ingest limit. In the tests, Postgres wrote about 650 events each second, and SQLite about 700. Postgres needs its own CPU and memory. In the tests, it had the same limits as the app. At the ingest limit, it used 28 % of one CPU on average and at most 230 MiB of memory.

## Common failures

| Symptom | Action |
|---|---|
| `Port 80 is in use` or `Port 443 is in use` | Find the process with `sudo ss -ltnp`. If it is nginx, Apache or Caddy, run the installer again with `--proxy=<server>`. For another process, ask the human. Ask the human before you stop it. |
| The web server answers `413` to an upload | The config of the web server has a body limit of less than 50 MiB. Use the config of the installer. |
| The web server answers `502` | The container stopped, or the port in the config is not the port of the container. Run `docker port mothtrap`. On RHEL, run `sudo setsebool -P httpd_can_network_connect 1`. |
| `The container stopped.` | Run `docker logs --tail 50 mothtrap`. Report the last error line. |
| The browser shows `Error 400` and `This address is not set up` | The app does not know the address in the browser. For a domain, set `APP_DOMAIN`. For the IP address of the server, set `APP_URL=http://<ip>:<port>`. To accept one more address, set `TRUSTED_HOSTS`. Then start the container again with the same volume. |
| The browser cannot open the domain | Run `getent hosts <domain>`. It must return the IP address of the server. If not, the DNS record is missing. |
| No HTTPS certificate | Make sure that ports 80 and 443 are open in the firewall. Caddy and certbot need both. |
| The SDK gets `403` | The key is not correct, or the key is not active. Copy the key from the first-run page again. |
| The ingest does not answer | Run `docker exec mothtrap curl -fsS http://127.0.0.1:8080/healthz`. Then run `docker exec mothtrap mothtrap doctor --json`. |
| The setup URL is lost | Run `docker exec mothtrap mothtrap setup-url --json`. |
| A user cannot log in | Run `docker exec mothtrap mothtrap user:password <email> --json`. Give the one-time link in `data` to the user. |
| A user cannot log in, and the login page has **Log in with single sign-on** | Run `docker exec mothtrap mothtrap doctor --json` and read the check `sso`. The one-time link works only for an instance owner. For one person, read [Repair the login of one person](docs/sso.md#repair-the-login-of-one-person). For the other problems, read [Troubleshooting](docs/sso.md#troubleshooting). |
| A user lost the two-factor device | Add `--reset-two-factor` to the command above. |
| `users_without_owner`, exit code `3` | Run `docker exec mothtrap mothtrap user:list --json`. Ask the human which user becomes the owner. |
