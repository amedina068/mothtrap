// An Express app with the rollbar package. POST /compat/checkout throws an
// error that the Express error handler of Rollbar sends, with the request,
// the person and one telemetry event.
//
// The case turns off two SDK features that hide what Mothtrap does:
// ignoreDuplicateErrors (the dedupe check tests the grouping of Mothtrap),
// and scrubFields and scrubHeaders (the PII check tests the scrubber of
// Mothtrap).
import express from 'express';
import Rollbar from 'rollbar';

import { watchConsole } from './sdk-console.js';

watchConsole({ prefix: 'SDK-ERROR' });

const rollbar = new Rollbar({
  accessToken: process.env.COMPAT_ROLLBAR_TOKEN,
  endpoint: process.env.COMPAT_ROLLBAR_ITEM_URL,
  environment: process.env.COMPAT_ENVIRONMENT || 'compat',
  payload: { code_version: process.env.COMPAT_RELEASE || 'node-rollbar@1.0.0', server: { root: '/app' } },
  ignoreDuplicateErrors: false,
  scrubFields: [],
  scrubHeaders: [],
  verbose: true,
});

class CompatCheckoutError extends Error {
  constructor(message) {
    super(message);
    this.name = 'CompatCheckoutError';
  }
}

function compatCheckout() {
  throw new CompatCheckoutError('compat node rollbar checkout failed');
}

const app = express();
app.use(express.urlencoded({ extended: false }));

app.get('/', (req, res) => res.send('ok'));

app.post('/compat/checkout', (req) => {
  req.rollbar_person = { id: 'compat-user-1', email: 'buyer@example.com' };
  rollbar.captureEvent({ message: 'compat breadcrumb' }, 'info');
  compatCheckout();
});

app.use(rollbar.errorHandler());
app.use((err, req, res, next) => {
  if (res.headersSent) {
    return next(err);
  }
  res.status(500).send('captured');
});

app.listen(8000, '127.0.0.1');
