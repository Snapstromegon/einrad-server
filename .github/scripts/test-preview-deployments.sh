#!/usr/bin/env bash
# Tests preview-deployments.sh against a fake `gh` that serves recorded
# GraphQL output and logs the other calls. Run: .github/scripts/test-preview-deployments.sh
set -euo pipefail

script=$(cd "$(dirname "$0")" && pwd)/preview-deployments.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"

# Deployments: the shared environment (payload, description only, junk), old
# per-PR environments, inactive ones, and unrelated environments.
cat > "$tmp/graphql.json" <<'JSON'
{"data":{"repository":{"deployments":{"nodes":[
 {"databaseId":1,"environment":"preview","state":"ACTIVE","description":"Preview of PR #12","payload":"{\"pr\":12}"},
 {"databaseId":2,"environment":"preview","state":"SUCCESS","description":"Preview of PR #14","payload":"{}"},
 {"databaseId":3,"environment":"preview","state":"INACTIVE","description":"Preview of PR #15","payload":"{\"pr\":15}"},
 {"databaseId":4,"environment":"preview","state":"ACTIVE","description":"something else","payload":"not json"},
 {"databaseId":5,"environment":"preview-pr-12","state":"ACTIVE","description":"Preview of PR #12","payload":"{}"},
 {"databaseId":6,"environment":"preview-pr-16","state":"IN_PROGRESS","description":null,"payload":null},
 {"databaseId":7,"environment":"staging","state":"ACTIVE","description":"Preview of PR #12","payload":"{\"pr\":12}"},
 {"databaseId":8,"environment":"preview-pr-17","state":"DESTROYED","description":null,"payload":"{}"},
 {"databaseId":9,"environment":"preview","state":"SUCCESS","description":"Clean preview of PR #18","payload":"{}"},
 {"databaseId":10,"environment":"preview","state":"SUCCESS","description":"Clean preview of PR #19","payload":"{\"pr\":19}"}
],"pageInfo":{"hasNextPage":false,"endCursor":null}}}}}
JSON
# 14: plain; 20: draft; 21: draft labelled preview; 22: draft labelled
# preview-clean only (no preview: the label only switches the mode); 23: draft
# with another label; 24: a fork's; 25: draft with both labels.
cat > "$tmp/prs.json" <<'JSON'
[{"number":14,"isDraft":false,"isCrossRepository":false,"labels":[]},
 {"number":20,"isDraft":true,"isCrossRepository":false,"labels":[]},
 {"number":21,"isDraft":true,"isCrossRepository":false,"labels":[{"name":"preview"}]},
 {"number":22,"isDraft":true,"isCrossRepository":false,"labels":[{"name":"preview-clean"}]},
 {"number":23,"isDraft":true,"isCrossRepository":false,"labels":[{"name":"bug"}]},
 {"number":24,"isDraft":false,"isCrossRepository":true,"labels":[{"name":"preview-clean"}]},
 {"number":25,"isDraft":true,"isCrossRepository":false,"labels":[{"name":"preview"},{"name":"preview-clean"}]}]
JSON

cat > "$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
case "$1 $2" in
  "api graphql") cat "$FAKE/graphql.json" ;;
  "pr list") cat "$FAKE/prs.json" ;;
  "api --method")
    printf '%s %s %s\n' "$3" "$4" "$*" | grep -o "^[A-Z]* [^ ]*\\|state=[a-z]*" | paste -sd' ' >> "$FAKE/calls.log"
    [ "${FAKE_FAIL_DELETE:-}" = "$4" ] && [ "$3" = DELETE ] && exit 1
    exit 0 ;;
  *) echo "unexpected gh call: $*" >&2; exit 99 ;;
esac
GH
chmod +x "$tmp/bin/gh"

export FAKE=$tmp PATH="$tmp/bin:$PATH" GITHUB_REPOSITORY=o/r
fails=0
check() { # name expected-calls (newline separated) -- run the script before
  if [ "$(sort "$tmp/calls.log")" = "$(printf '%s\n' "$2" | sort)" ]; then echo "ok   $1"
  else echo "FAIL $1"; echo "--- got"; cat "$tmp/calls.log"; echo "--- want"; printf '%s\n' "$2"; fails=1; fi
}
run() { : > "$tmp/calls.log"; "$script" "$@" > "$tmp/out.log" 2>&1 || { echo "script failed: $*"; cat "$tmp/out.log"; fails=1; }; }

# PR 12: the shared deployment (payload) and the old environment's one; not
# the "staging" deployment that merely looks alike.
run deactivate --pr 12
check "--pr 12" "POST repos/o/r/deployments/1/statuses state=inactive
DELETE repos/o/r/deployments/1
POST repos/o/r/deployments/5/statuses state=inactive
DELETE repos/o/r/deployments/5"

# PR 14: found by its description, as the payload has no pr.
run deactivate --pr 14
check "--pr 14 (description)" "POST repos/o/r/deployments/2/statuses state=inactive
DELETE repos/o/r/deployments/2"

# PR 15: inactive already, so only deleted.
run deactivate --pr 15
check "--pr 15 (inactive)" "DELETE repos/o/r/deployments/3"

# PR 18: a clean preview, found by its description; PR 19 by its payload.
run deactivate --pr 18
check "--pr 18 (clean description)" "POST repos/o/r/deployments/9/statuses state=inactive
DELETE repos/o/r/deployments/9"
run deactivate --pr 19
check "--pr 19 (clean payload)" "POST repos/o/r/deployments/10/statuses state=inactive
DELETE repos/o/r/deployments/10"

# --keep [12]: everything but PR 12; PR 14 is open now (prs.json), so it stays
# too. Left: 3 (15, inactive), 6 (16), 8 (17, destroyed), 9 (18), 10 (19).
run deactivate --keep '[12]'
check "--keep [12]" "DELETE repos/o/r/deployments/3
POST repos/o/r/deployments/6/statuses state=inactive
DELETE repos/o/r/deployments/6
DELETE repos/o/r/deployments/8
POST repos/o/r/deployments/9/statuses state=inactive
DELETE repos/o/r/deployments/9
POST repos/o/r/deployments/10/statuses state=inactive
DELETE repos/o/r/deployments/10"

# A failing delete doesn't fail the script.
FAKE_FAIL_DELETE=repos/o/r/deployments/1 run deactivate --pr 12
grep -q "Could not delete deployment 1" "$tmp/out.log" && echo "ok   delete failure is a warning" \
  || { echo "FAIL delete failure not reported"; fails=1; }

# Not 20 (draft), 22 (draft, only preview-clean), 23 (draft, other label), 24
# (fork); drafts labelled preview (with or without preview-clean) count.
[ "$("$script" open-previews)" = "[14,21,25]" ] && echo "ok   open-previews" || { echo "FAIL open-previews"; fails=1; }
"$script" deactivate --pr 0 2> /dev/null && { echo "FAIL --pr 0 accepted"; fails=1; } || echo "ok   rejects --pr 0"

exit "$fails"
