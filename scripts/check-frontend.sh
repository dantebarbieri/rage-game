#!/usr/bin/env bash
# Checks a running frontend. It asks for what the proxy in front of it would, and
# for the same with /rage still there, as with docker compose.
#
#   bash scripts/check-frontend.sh http://localhost:8080
#
# With a command that prints its logs, it checks instead that those never repeat
# the private parts of an address. The game server has to be stopped for that, so
# that requests fail.
#
#   bash scripts/check-frontend.sh http://localhost:8080 docker compose logs frontend
set -euo pipefail
site=$1
shift
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failed=0
report() {
  echo "$1"
  [[ $1 == ok* ]] || failed=1
}

# expect <pattern for the status or a header> <path or other options for curl>
expect() {
  local answer
  answer=$(curl -sS -D - -o /dev/null -e "$site/rage/shared/leak-referer?leak-referer" "${@:2}" | tr -d '\r')
  if grep -qiE "$1" <<<"$answer"; then
    report "ok   ${*:2:1} $1" | cut -c1-120
  else
    report "FAIL ${*:2} $1: $answer"
  fi
}

if [ $# = 0 ]; then
  expect '^HTTP/1.1 302' "$site/rage"
  expect '^location: /rage/$' "$site/rage"
  for base in "$site" "$site/rage"; do
    expect '^HTTP/1.1 200' "$base/"
    expect '^cache-control: no-cache$' "$base/rooms/ABC234"
    expect '^content-type: application/javascript' "$base/sw.js"
    expect '^cache-control: no-cache$' "$base/sw.js"
    expect '^HTTP/1.1 404' "$base/assets/missing.js"
    expect '^content-type: application/json' "$base/api/meta"
    token=0123456789abcdef0123456789abcdef01234567
    expect '^HTTP/1.1 200' "$base/shared/$token?x"
    expect '^cache-control: no-store$' "$base/shared/$token"
    expect '^referrer-policy: no-referrer$' "$base/shared/$token"
    expect '^x-robots-tag: noindex, nofollow, noarchive$' "$base/shared/$token"
    expect '^x-content-type-options: nosniff$' "$base/shared/$token"
    expect "^link: </rage/api/shared/$token>; rel=\"alternate\"; type=\"application/json\"$" "$base/shared/$token"
    expect '^x-robots-tag: noindex, nofollow, noarchive$' "$base/api/shared/$token"
  done
  exit $failed
fi

head -c 3000000 /dev/zero >"$work/large"
long=$(head -c 40000 /dev/zero | tr '\0' a)
for base in "$site" "$site/rage"; do
  expect '^HTTP/1.1 200' "$base/rooms/ABC234?leak-query"
  expect '^HTTP/1.1 200' "$base/shared/leak-share?leak-query"
  expect '^HTTP/1.1 200' "$base/%73hared/leak-share"
  expect '^HTTP/1.1 200' "$base/shared%2Fleak-share"
  expect '^HTTP/1.1 404' "$base/assets/missing.js?leak-query"
  expect '^HTTP/1.1 50[24]' "$base/api/meta?leak-query"
  expect '^HTTP/1.1 50[24]' "$base/api/shared/leak-share?leak-query"
  expect '^HTTP/1.1 413' "$base/api/rooms?leak-query" --data-binary "@$work/large"
  expect '^HTTP/1.1 400' "$base/rooms/ABC234?leak-query" -H 'Host: a b'
  expect '^HTTP/1.1 414' "$base/rooms/ABC234?leak-query$long"
done
sleep 1
"$@" >"$work/log" 2>&1
for line in 'GET /api/meta" 50[24] [0-9]+ 50[24]' 'GET /api/shared/" 50' 'POST /api/rooms" 413' 'GET /rage/shared/" 200'; do
  if grep -qE "$line" "$work/log"; then report "ok   logged: $line"; else report "FAIL not logged: $line"; fi
done
if grep -m 5 leak- "$work/log"; then report 'FAIL the log repeats private addresses'; else report 'ok   nothing private in the log'; fi
exit $failed
