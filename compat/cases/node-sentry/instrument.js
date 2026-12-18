// @sentry/node must start before the app loads Express. run.sh loads this
// file with `node --import ./instrument.js`.
//
// The Dedupe integration of the SDK drops an error that is equal to the
// error before it. The dedupe check tests the grouping of Mothtrap, so the
// case removes this integration.
import * as Sentry from '@sentry/node';

import { watchConsole } from './sdk-console.js';

watchConsole({ prefix: process.env.COMPAT_SDK_PREFIX || 'SDK-ERROR' });

Sentry.init({
  dsn: process.env.COMPAT_SENTRY_DSN,
  environment: process.env.COMPAT_ENVIRONMENT || 'compat',
  release: process.env.COMPAT_RELEASE || 'node-sentry@1.0.0',
  debug: true,
  integrations: (defaults) => defaults.filter((integration) => integration.name !== 'Dedupe'),
});
