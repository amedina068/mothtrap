#!/bin/sh
# Sends the checkout request of a backend case. The request carries the three
# secrets of the PII check: a password field, a session cookie, and an
# Authorization header. Mothtrap must not store these values.
#
#   send-checkout.sh <url> [count]
set -u
url="$1"
count="${2:-10}"
i=1
while [ "$i" -le "$count" ]; do
    code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 30 -X POST "$url?step=pay" \
        -H "Authorization: Bearer $COMPAT_SECRET_TOKEN" \
        -H "Cookie: session=$COMPAT_SECRET_COOKIE" \
        -H 'Accept: application/json' \
        --data-urlencode 'email=buyer@example.com' \
        --data-urlencode "password=$COMPAT_SECRET_PASSWORD")
    echo "checkout request $i: HTTP $code"
    i=$((i + 1))
done
