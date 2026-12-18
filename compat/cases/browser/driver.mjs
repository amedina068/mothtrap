// The driver of the browser case. It serves dist/ on http://localhost:8000
// and opens one page for each target of COMPAT_TARGETS in Chromium, Firefox
// or WebKit. The SDK in the page sends to http://mothtrap:8080 (the proxy),
// a different origin, so the browser does the real CORS checks.
//
// Output lines for the orchestrator:
//   SDK-ERROR[<tag>]: ...   an SDK error, a CORS error or a failed request
//   COMPAT-FAIL[<tag>]: ... the driver could not run the target
import { readFile } from 'node:fs/promises';
import http from 'node:http';

import { chromium, firefox, webkit } from 'playwright';

const env = process.env;
const targets = JSON.parse(env.COMPAT_TARGETS || '[]');
const secrets = { password: env.COMPAT_SECRET_PASSWORD, cookie: env.COMPAT_SECRET_COOKIE, token: env.COMPAT_SECRET_TOKEN };
const engines = { chromium, firefox, webkit };

// The scenarios of each page, with the count of errors. compat/cases/browser/case.json has the same list.
const scenarios = {
  'sentry-browser': [['uncaught', 10], ['rejection', 1]],
  'sentry-vue': [['vue-breadcrumbs', 1], ['click:#vue-throw', 10], ['rejection', 1]],
  'sentry-react': [['uncaught', 10], ['boundary', 1], ['rejection', 1]],
  'rollbar-js': [['uncaught', 10], ['rejection', 1]],
};

for (const name of ['@sentry/browser', '@sentry/vue', '@sentry/react', 'rollbar', 'playwright']) {
  const file = new URL(`./node_modules/${name}/package.json`, import.meta.url);
  console.log(`COMPAT-VERSION: ${name} ${JSON.parse(await readFile(file, 'utf8')).version}`);
}

const types = { '.html': 'text/html', '.js': 'text/javascript' };
const server = http.createServer(async (req, res) => {
  const path = new URL(req.url, 'http://localhost').pathname;
  if (path === '/compat-fetch') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end('{"ok":true}');
    return;
  }
  try {
    const body = await readFile(new URL(`./dist${path}`, import.meta.url));
    res.writeHead(200, { 'Content-Type': types[path.slice(path.lastIndexOf('.'))] || 'text/plain' });
    res.end(body);
  } catch {
    res.writeHead(404);
    res.end();
  }
});
await new Promise((resolve) => server.listen(8000, '127.0.0.1', resolve));

const isSdkError = (text) =>
  /Sentry Logger \[error\]/.test(text) ||
  /Sentry responded with status code/.test(text) ||
  // rollbar.js also writes each item with verbose: true. Only the transport errors count.
  /^Rollbar: (Error reporting|Received error|.*Api error|Could not)/.test(text) ||
  /(CORS|Cross-Origin|Access-Control-Allow-Origin)/i.test(text);
const clean = (text) => text.replace(/\s+/g, ' ').slice(0, 300);

async function visit(browser, tag, prefix, sdk, endpoints, steps) {
  const context = await browser.newContext();
  const page = await context.newPage();
  page.on('console', (message) => {
    const text = message.text();
    if (isSdkError(text)) console.log(`${prefix}[${tag}]: ${clean(text)}`);
  });
  page.on('requestfailed', (request) => {
    if (request.url().includes('mothtrap:8080')) {
      const path = new URL(request.url()).pathname;
      console.log(`${prefix}[${tag}]: ${request.method()} ${path} failed in the browser: ${request.failure()?.errorText}`);
    }
  });
  const config = {
    dsn: endpoints.sentry_dsn,
    token: endpoints.rollbar_client_token,
    endpoint: endpoints.rollbar_endpoint,
    itemUrl: endpoints.rollbar_item_url,
    environment: env.COMPAT_ENVIRONMENT || 'compat',
    release: env.COMPAT_RELEASE || 'browser@1.0.0',
    secrets,
  };
  const hash = Buffer.from(JSON.stringify(config)).toString('base64url');
  await page.goto(`http://localhost:8000/${sdk}.html#${hash}`);
  await page.waitForFunction(() => window.compat && window.compat.ready, null, { timeout: 15000 });
  for (const [scenario, count] of steps) {
    if (scenario.startsWith('click:')) {
      // A native click, as a user makes it.
      for (let i = 0; i < count; i++) await page.click(scenario.slice(6));
      await page.waitForTimeout(300);
    } else {
      await page.evaluate(([s, n]) => window.compat.run(s, n), [scenario, count]);
    }
  }
  await page.evaluate(() => window.compat.flush());
  await page.waitForTimeout(300);
  await context.close();
}

const browsers = {};
for (const target of targets) {
  const { sdk, browser: engine } = target.axes;
  try {
    browsers[engine] ??= await engines[engine].launch();
    await visit(browsers[engine], target.tag, 'SDK-ERROR', sdk, target, scenarios[sdk]);
    if (target.limited) {
      // A 429 is the expected result here, so the SDK log lines are not errors.
      const burst = Number(env.COMPAT_BURST || 6);
      await visit(browsers[engine], `${target.tag}.limited`, 'SDK-LOG', sdk, target.limited, [['burst', burst]]);
    }
    console.log(`done: ${target.id}`);
  } catch (error) {
    console.log(`COMPAT-FAIL[${target.tag}]: ${clean(String(error && error.message ? error.message : error))}`);
  }
}

for (const browser of Object.values(browsers)) await browser.close();
server.close();
