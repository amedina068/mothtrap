// rollbar.js on a plain page. The page turns off two SDK features that hide
// what Mothtrap does: ignoreDuplicateErrors (the dedupe check tests the
// grouping of Mothtrap), and scrubFields (the PII check tests the scrubber of
// Mothtrap).
import Rollbar from 'rollbar';

import { config, install, makeBreadcrumbs, rejectUnhandled, secretContext, sleep, throwUncaught } from './common.js';

const rollbar = new Rollbar({
  accessToken: config.token,
  endpoint: config.itemUrl,
  environment: config.environment,
  captureUncaught: true,
  captureUnhandledRejections: true,
  ignoreDuplicateErrors: false,
  scrubFields: [],
  autoInstrument: { log: true, network: true },
  verbose: true,
  payload: {
    code_version: config.release,
    client: { javascript: { code_version: config.release } },
    person: { id: 'compat-user-1', email: 'buyer@example.com' },
    custom: { compat_form: secretContext },
  },
});

install({
  async run(scenario, count) {
    if (scenario === 'uncaught') {
      await makeBreadcrumbs();
      await throwUncaught('rollbar.js', count);
    } else if (scenario === 'rejection') {
      await rejectUnhandled('rollbar.js', count);
    }
  },
  // rollbar.js has no flush. Its queue sends each item at once, so a short
  // wait is enough.
  flush: () => sleep(1500),
});
window.rollbar = rollbar;
