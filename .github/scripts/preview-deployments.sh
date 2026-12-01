#!/usr/bin/env bash
# The GitHub side of the PR previews, for preview-teardown.yml:
#
#   .github/scripts/preview-deployments.sh open-previews
#     Prints the open PRs into main that should have a preview as a JSON list,
#     e.g. [12,14]: from a branch of this repository, not a draft or labelled
#     `preview` or `preview-clean`. Also dependabot's: the list only keeps previews, and one of
#     its PRs has a preview only if a person triggered one.
#
#   .github/scripts/preview-deployments.sh deactivate --pr <n>
#   .github/scripts/preview-deployments.sh deactivate --keep '[<n>,...]'
#     Marks the deployments of the PR's preview, or of every PR's but those
#     of the list, inactive and deletes them (when GitHub allows), so the PR
#     no longer links the preview. They are the deployments in the shared
#     environment `preview` (the PR in the payload or description) and in the
#     old environments `preview-pr-<n>`. Inactive ones are only deleted, so
#     a nightly run only changes what a teardown missed. --keep also
#     keeps the PRs that open-previews lists by now: one that got a preview
#     while the playbook ran keeps its link.
#
# Needs gh with GH_TOKEN (pull-requests: read, deployments: write), jq and
# GITHUB_REPOSITORY; GITHUB_SERVER_URL and GITHUB_RUN_ID link the run as the
# status' log.
set -euo pipefail

BASE=main

usage() {
  cat >&2 <<USAGE
Usage: $0 open-previews
       $0 deactivate --pr <n>
       $0 deactivate --keep '[<n>,...]'
USAGE
  exit 2
}

open_previews() {
  gh pr list --repo "$GITHUB_REPOSITORY" --base "$BASE" --state open --limit 1000 \
    --json number,isDraft,isCrossRepository,labels \
    | jq -c '[.[] | select((.isCrossRepository | not)
                            and ((.isDraft | not)
                                 or any(.labels[]; .name == "preview" or .name == "preview-clean")))
              | .number] | sort'
}

# One line per deployment: <id> <PR> <state>. A deployment belongs to a PR if
# it is in the shared environment `preview` (the PR number is in its payload
# {"pr": <n>}, or in its description "Preview of PR #<n>" or "Clean preview of
# PR #<n>") or in one of the
# old per-PR environments `preview-pr-<n>` of earlier runs.
preview_deployments() {
  # shellcheck disable=SC2016 # GraphQL variables, not shell ones.
  gh api graphql --paginate -f owner="${GITHUB_REPOSITORY%%/*}" -f name="${GITHUB_REPOSITORY#*/}" -f query='
    query($owner: String!, $name: String!, $endCursor: String) {
      repository(owner: $owner, name: $name) {
        deployments(first: 100, after: $endCursor) {
          nodes { databaseId environment state description payload }
          pageInfo { hasNextPage endCursor }
        }
      }
    }' \
    | jq -r '.data.repository.deployments.nodes[]
             | (if .environment == "preview" then
                  ((.payload // "" | try fromjson catch null | objects | .pr | numbers | tostring
                    | select(test("^[1-9][0-9]*$")))
                   // (.description // "" | capture("^(Clean p|P)review of PR #(?<pr>[1-9][0-9]*)$")? | .pr))
                else (.environment | capture("^preview-pr-(?<pr>[1-9][0-9]*)$")? | .pr) end) as $pr
             | select($pr) | "\(.databaseId) \($pr) \(.state)"'
}

# Marks the deployments of the PRs that are (listed) or aren't (unlisted) in
# the list inactive and then deletes them, e.g. `deactivate listed " 12 "` or
# `deactivate unlisted " 12 14 "`. Deleting is best effort: GitHub only
# deletes inactive deployments, and a failure leaves an inactive one behind
# that the next run tries again.
deactivate() {
  local which=$1 list=$2 deployments id pr state failed=0
  deployments=$(preview_deployments)
  while read -r id pr state; do
    [ -n "$id" ] || continue
    if [[ $list == *" $pr "* ]]; then [ "$which" = listed ] || continue
    else [ "$which" = unlisted ] || continue; fi
    case $state in
      INACTIVE|DESTROYED) ;;
      *)
        echo "Marking deployment $id of the preview of PR #$pr ($state) inactive."
        gh api --method POST "repos/$GITHUB_REPOSITORY/deployments/$id/statuses" -f state=inactive \
          -f "log_url=${GITHUB_SERVER_URL:-https://github.com}/$GITHUB_REPOSITORY/actions/runs/${GITHUB_RUN_ID:-}" \
          --silent || { failed=1; continue; } ;;
    esac
    echo "Deleting deployment $id of the preview of PR #$pr."
    gh api --method DELETE "repos/$GITHUB_REPOSITORY/deployments/$id" --silent \
      || echo "Could not delete deployment $id; it stays inactive." >&2
  done <<< "$deployments"
  return "$failed"
}

case "${1:-} ${2:-}" in
  "open-previews ")
    [ "$#" = 1 ] || usage
    open_previews ;;
  "deactivate --pr")
    [ "$#" = 3 ] && [[ $3 =~ ^[1-9][0-9]*$ ]] || usage
    deactivate listed " $3 " ;;
  "deactivate --keep")
    [ "$#" = 3 ] && jq -en --argjson keep "$3" \
      '$keep | type == "array" and all(.[]; type == "number" and . >= 1 and . == floor)' \
      > /dev/null 2>&1 || usage
    now=$(open_previews)
    deactivate unlisted " $(jq -rn --argjson keep "$3" --argjson now "$now" '$keep + $now | unique | join(" ")') " ;;
  *)
    usage ;;
esac
