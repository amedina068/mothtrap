# Alerts

Mothtrap sends an alert when an error starts, comes back, gets worse or gets many events. An alert goes to one or more channels. This page tells when Mothtrap sends an alert, and how to add each type of channel.

- A **channel** is a place that gets alerts, for example a Slack channel or an email address. The channels are on the page **Channels**, and all the projects of the organization can use them.
- A **rule** tells when a project sends an alert, and to which channels. The rules are on the page **Alerts** of the project.

An owner or an admin can change the channels and the rules. Each member can see them.

## Add a channel

1. Open **Channels**. Click **Add a channel**.
2. Select the type. Enter its fields.
3. Click **Add the channel**, then **Send a test**.
4. If the new channel has the button **Add to all alert rules**, click it. Or open **Alerts** in a project and select the channel in a rule.

| Channel | What you need | Steps |
|---|---|---|
| Email | An address. The server must send email. | [Set up email](../README.md#set-up-email) |
| Slack | The URL of an incoming webhook | [Slack](#slack) |
| Microsoft Teams | The URL of a workflow | [Send alerts to Microsoft Teams](../README.md#send-alerts-to-microsoft-teams) |
| Google Chat | The link of an incoming webhook | [Send alerts to Google Chat](../README.md#send-alerts-to-google-chat) |
| Discord | The URL of a webhook | [Discord](#discord) |
| Telegram | A bot token and a chat ID | [Send alerts to Telegram](../README.md#send-alerts-to-telegram) |
| PagerDuty | The integration key of a service | [Send alerts to PagerDuty](../README.md#send-alerts-to-pagerduty) |
| Webhook | A URL of your own server | [Signed webhook](#signed-webhook) |

## The rules

A new project has two rules: **New issues** and **Regressions**. To add a rule, open **Alerts** in the project and click **New rule**.

| Send when | The rule sends an alert |
|---|---|
| A new issue | When an error occurs for the first time. |
| A resolved issue comes back | When a resolved issue gets a new event, or when a mute ends by itself. |
| An issue gets many events | When one issue gets the number of events that you set, in the minutes that you set. |

Two fields make a rule more specific:

- **Environment.** The rule looks only at the events of this environment, for example `production`.
- **Level.** The rule looks only at this level or a more severe one. If an issue gets worse and reaches the level later, the rule sends an alert then.

A rule for many events also has a **cooldown**. In this time, the rule sends at most one alert for each issue. The default is 60 minutes.

A muted issue sends no alert until its mute ends. If two rules match and use the same channel, the channel gets one alert.

## Many alerts at once

A bad deploy can start hundreds of issues. A rule sends its first 10 alerts of 5 minutes one by one. It holds the others. At the end of the 5 minutes, it sends one message with the count of the held alerts, up to 5 of their issues, and a link to the issue list.

The events of a browser key and the events of a server key have separate limits. So many errors in a browser do not hold the alert of a server error.

## If a send fails

Mothtrap tries a send 3 times. The second try is after 10 seconds, and the third try is 60 seconds later. If Telegram or PagerDuty gives a time to wait, Mothtrap uses that time. If the cause needs a person, for example a wrong PagerDuty key, Mothtrap does not try again.

The card of the channel shows the last failure and its cause. The next successful send removes it.

## Slack

1. Open <https://api.slack.com/apps>. Click **Create New App**, then **From scratch**. Enter a name, for example `Mothtrap`, and select your workspace.
2. Open **Incoming Webhooks**. Set **Activate Incoming Webhooks** to **On**.
3. Click **Add New Webhook to Workspace**. Select the Slack channel that gets the alerts.
4. Copy the webhook URL. It starts with `https://hooks.slack.com/`.
5. In Mothtrap, open **Channels**. Click **Add a channel**. Select **Slack**.
6. Paste the URL. Click **Add the channel**, then **Send a test**.

A webhook posts to one Slack channel. For a second Slack channel, make a second webhook.

The URL is a secret. A person who has it can post to the Slack channel. Mothtrap stores it encrypted and shows only its host.

## Discord

1. In Discord, open the settings of the channel that gets the alerts. You need the permission **Manage Webhooks**.
2. Open **Integrations**, then **Webhooks**. Click **New Webhook**.
3. Click **Copy Webhook URL**. The URL starts with `https://discord.com/api/webhooks/`.
4. In Mothtrap, open **Channels**. Click **Add a channel**. Select **Discord**.
5. Paste the URL. Click **Add the channel**, then **Send a test**.

The URL is a secret. A person who has it can post to the Discord channel. Mothtrap stores it encrypted and shows only its host.

## Signed webhook

A webhook channel sends each alert to your own server, as a `POST` request with a JSON body and a signature. Use it to start your own automation, or for a tool that has no channel type.

1. In Mothtrap, open **Channels**. Click **Add a channel**. Select **Webhook**.
2. Enter the URL. Click **Add the channel**.
3. Copy the signing secret. It starts with `whsec_`, and Mothtrap shows it one time.
4. Click **Send a test**.

To get a new secret, edit the channel and select **Make a new signing secret**. The old secret stops at once.

Your server must answer with a `2xx` status in 10 seconds. Mothtrap does not follow redirects. All other answers are a failed send.

The URL must go to a public address. To use an address in a private network, read [Run in production](../README.md#run-in-production).

### Headers

| Header | Value |
|---|---|
| `X-Mothtrap-Event` | The type of the message, for example `issue.new`. |
| `X-Mothtrap-Delivery` | The id of the alert. A second try has the same id, so use it to ignore a repeat. |
| `X-Mothtrap-Timestamp` | The time of the send, in Unix seconds. |
| `X-Mothtrap-Signature` | `sha256=` and the HMAC-SHA256 of `<timestamp>.<raw body>`, in hexadecimal. The key is the signing secret. |

### Body

```json
{
  "type": "issue.new",
  "delivery_id": "0b8f0c0e-3f6a-4c1e-9a55-1f2d3c4b5a69",
  "created_at": "2026-12-14T10:00:00Z",
  "project": { "id": 7, "name": "Backend" },
  "issue": {
    "id": 42,
    "title": "RuntimeException: The payment failed",
    "culprit": "app/Billing/Charge.php in charge",
    "level": "error",
    "status": "unresolved",
    "times_seen": 12,
    "first_seen": "2026-12-14T09:00:00Z",
    "last_seen": "2026-12-14T09:59:59Z",
    "url": "https://errors.example.com/projects/7/issues/42"
  },
  "event": {
    "event_id": "5a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
    "environment": "production",
    "release": "v1.2.3"
  },
  "rule": { "name": "New issues" },
  "data": null
}
```

| `type` | When | `data` |
|---|---|---|
| `issue.new` | An issue is new. | `null` |
| `issue.regression` | An issue comes back. | `null`, or an object. It has `mute` if a mute ended, and `level` and `previous_level` if the level rose. |
| `issue.threshold` | An issue got many events. | `count` and `window_minutes` |
| `issue.escalation` | An issue got worse. | `level` and `previous_level` |
| `alert.held` | A rule held some alerts. | `count`, `window_minutes`, `url` and `issues` |
| `test` | A person clicked **Send a test**. | `channel` |

In `alert.held` and in `test`, `issue` and `event` are `null`. In `test`, `project` and `rule` are also `null`. The `culprit`, the `environment` and the `release` can be `null`. If the alert is about one event, `event` has the `url` of its page. A later version can add keys, so ignore a key that you do not know.

### Verify the signature

Calculate the signature with the raw body, before you parse the JSON. Compare the two values in constant time. Refuse a request with a timestamp that is more than 5 minutes old, so that a person cannot send an old request again.

Node.js:

```js
import { createHmac, timingSafeEqual } from 'node:crypto';

// `body` is the raw body, as a string or a Buffer.
export function isFromMothtrap(headers, body, secret) {
  const timestamp = headers['x-mothtrap-timestamp'] ?? '';
  const received = Buffer.from(headers['x-mothtrap-signature'] ?? '');
  const expected = Buffer.from(
    'sha256=' + createHmac('sha256', secret).update(`${timestamp}.`).update(body).digest('hex'),
  );
  const recent = Math.abs(Date.now() / 1000 - Number(timestamp)) < 300;

  return recent && received.length === expected.length && timingSafeEqual(received, expected);
}
```

PHP:

```php
// $body is the raw body, for example file_get_contents('php://input') or $request->getContent().
function isFromMothtrap(string $timestamp, string $signature, string $body, string $secret): bool
{
    $expected = 'sha256='.hash_hmac('sha256', $timestamp.'.'.$body, $secret);

    return abs(time() - (int) $timestamp) < 300 && hash_equals($expected, $signature);
}
```

Python:

```python
import hashlib
import hmac
import time


# `body` is the raw body, as bytes.
def is_from_mothtrap(timestamp: str, signature: str, body: bytes, secret: str) -> bool:
    if not timestamp.isdecimal() or abs(time.time() - int(timestamp)) >= 300:
        return False

    digest = hmac.new(secret.encode(), timestamp.encode() + b"." + body, hashlib.sha256).hexdigest()

    return hmac.compare_digest(f"sha256={digest}".encode(), signature.encode())
```

## Read and change the rules with the API

The REST API and the MCP server can list the channels and the rules, and create a rule. Read [Read and change the alerts of a project](../README.md#read-and-change-the-alerts-of-a-project).
