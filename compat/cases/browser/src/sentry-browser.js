// @sentry/browser on a plain page. The Dedupe integration drops an error
// that is equal to the error before it. The dedupe check tests the grouping of
// Mothtrap, so the page removes this integration.
import * as Sentry from '@sentry/browser';

import { config, install, makeBreadcrumbs, rejectUnhandled, secretContext, throwUncaught } from './common.js';

Sentry.init({
  dsn: config.dsn,
  environment: config.environment,
  release: config.release,
  debug: true,
  integrations: (defaults) => defaults.filter((integration) => integration.name !== 'Dedupe'),
});
Sentry.setUser({ id: 'compat-user-1', email: 'buyer@example.com' });
Sentry.setTag('compat_case', 'browser');
Sentry.setContext('compat_form', secretContext);

install({
  async run(scenario, count) {
    if (scenario === 'uncaught') {
      await makeBreadcrumbs();
      await throwUncaught('browser', count);
    } else if (scenario === 'rejection') {
      await rejectUnhandled('browser', count);
    }
  },
  flush: () => Sentry.flush(5000),
});
