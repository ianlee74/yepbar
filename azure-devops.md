# Azure DevOps provider reference

Companion to [spec.md](spec.md). It holds what the Azure DevOps (ADO) module needs: requests, matching rules, writes and the test fixture. The original brief says its requests were in use in an earlier tool, except paging. Items marked *check* are unconfirmed.

## 1. Sign-in

**Azure CLI.** Run `az account get-access-token --resource 499b84ac-1321-427f-aa17-267ca6975798 -o json`, adding `--tenant` when the account names one. The resource is ADO itself and the same for everyone. Read `accessToken` and `expires_on` (epoch seconds). Header: `Authorization: Bearer <token>`. On Windows the CLI is `az.cmd`; start it without a console window.

- Cache in memory only, for at most an hour and only while more than 5 minutes from expiry. With no readable expiry (older CLI versions), for 5 minutes. Starting the CLI is the heaviest thing the app does, so it also runs below normal priority. Give it 90 s, then end it and everything it started. Running out of time is a failed read, not a sign-out.
- Drop the cache when `msal_token_cache.json`, `msal_token_cache.bin` or `azureProfile.json` changes (existence, time or size) in `$AZURE_CONFIG_DIR` or `~/.azure`.
- On HTTP 401, or 203 (ADO's sign-in page), ask the CLI again and retry a **read** once. Reads refused together share one call to the CLI. The CLI may return the same token, so a second failure is reported as "sign in again", mentioning the tenant.
- Writes never use the app's cached token. Ask the CLI again for each write, including the re-check just before it. The check that fills the confirm dialog may use the cached token, because it sends nothing and starting the CLI takes a second or more.

**PAT.** Header: `Authorization: Basic base64(":" + pat)`, one per organization.

| Need | Scope |
|---|---|
| Read PRs, threads, policies | `vso.code` |
| Vote on and complete PRs | `vso.code_write` |
| Read builds and approvals | `vso.build` |
| Decide approvals | `vso.build_execute` and `vso.pipelineresources_use` |
| Read group membership | `vso.identity` |

*Check:* the names of these scopes on the PAT page, and that `connectionData` works with such a PAT. The brief says Entra sign-in doesn't support personal Microsoft accounts for ADO, so those users need a PAT.

## 2. Identity and groups

**Me:** `GET https://dev.azure.com/{org}/_apis/connectionData` gives `authenticatedUser.id`, `.providerDisplayName` and `.descriptor`. Cache for 5 minutes. A write always reads it fresh; the confirm dialog's check may use the cached one.

**My groups:** `GET https://vssps.dev.azure.com/{org}/_apis/identities?descriptors={descriptor}&queryMembership=expandedUp&api-version=7.1`, field `value[0].memberOf`.

**Descriptors come in two styles.** The documentation's examples show `descriptor` as `Microsoft.TeamFoundation.Identity;S-1-9-…`, and `subjectDescriptor` as `vssgp.…` or `aad.…`. Approvals and PR reviewers may use the second style, so comparing `memberOf` directly could silently match nothing. Instead:

1. Read `memberOf`.
2. Resolve those descriptors with the same identities call, in batches, to get each group's `id` and `subjectDescriptor`.
3. Keep all three forms, in lower case, and match a reviewer or approver on any of them.
4. Cache for 5 minutes. If it can't be read, no group counts as mine, and the panel says group membership is unavailable.

## 3. Reads

`{base}` = `https://dev.azure.com/{org}/{project}/_apis`, with names URL-encoded.

| Read | Request | Fields used |
|---|---|---|
| Active PRs | `GET {base}/git/pullrequests?searchCriteria.status=active&$top=200&$skip={n}&api-version=7.1`; page until a short page | `pullRequestId, title, isDraft, mergeStatus, sourceRefName, targetRefName, createdBy{id,displayName}, reviewers[]{id,vote,displayName}, autoCompleteSetBy, creationDate, lastMergeSourceCommit.commitId, repository{id,name,project.id}` |
| PR work items | `GET {base}/git/repositories/{repoId}/pullRequests/{id}/workitems?api-version=7.1` | `value[].id` |
| PR threads | `GET {base}/git/repositories/{repoId}/pullRequests/{id}/threads?api-version=7.1` | `status, isDeleted, comments[]{content,commentType}` |
| PR policies | `GET {base}/policy/evaluations?artifactId={enc}&api-version=7.1-preview.1`, where `enc` is the encoded `vstfs:///CodeReview/CodeReviewId/{projectId}/{prId}` | `status, configuration.isBlocking, configuration.settings.displayName` (else `configuration.type.displayName`), `context.buildId` |
| Active runs | `GET {base}/build/builds?statusFilter=inProgress,notStarted&$top=50&queryOrder=queueTimeDescending&api-version=7.1` | `id, buildNumber, status, definition.name, repository.name, sourceBranch, requestedFor.displayName, queueTime, startTime` |
| Runs behind my approvals that the list above left out, once each | `GET {base}/build/builds?buildIds={ids}&api-version=7.1` | `id, queueTime` |
| Pending approvals | `GET {base}/pipelines/approvals?state=pending&$expand=steps,permissions&api-version=7.1-preview.1` | `id, instructions, steps[]{status, assignedApprover{id,descriptor,displayName}}, pipeline.name, pipeline.owner{id = build id, name = run number}` |
| Approvals assigned to me | same path, `?state=pending&userIds={myId}&api-version=7.1-preview.1` | `value[].id` |
| Run timeline | `GET {base}/build/builds/{buildId}/timeline?api-version=7.1` | `records[]{id,parentId,type,name,state,result}` |
| Gate's environment | `GET {base}/pipelines/checks/runs/{checkpointId}?$expand=1&api-version=7.1-preview.1` | `checkRuns[].checkConfigurationRef.resource{type,name}` |

Also read:
- **On PR reviewers:** `isRequired`, `hasDeclined`, `votedFor` (the groups a person's vote counted for) and `isContainer`. `isContainer` is deprecated, so prefer the descriptor type.
- **On approvals:** `executionOrder`, `minRequiredApprovers`, `blockedApprovers`, and `permissions` on both the approval and its steps.

**Votes:** 10 approved, 5 approved with suggestions, 0 none, -5 waiting for author, -10 rejected.

**Open threads:** status `active` or `pending` (numeric 1 or 6). A thread with no status is a system thread.

**Mergeability:** ready when `mergeStatus` is `succeeded` and every blocking policy is `approved` or `notApplicable`.

**Stage and environment of an approval.** In the run's timeline, find the record of type `Checkpoint.Approval` whose `id` equals the approval id. Its parent is the checkpoint; the checkpoint's parent is the stage. The environment is the checkpoint run's resource of type `environment`, or its first named resource. If either is missing, say so ("environment unknown") rather than hide the row.

**Failed stage of a live run.** The first timeline record with `type == "Stage"` and `result == "failed"`. A queued run may have no timeline yet (404 or empty); that is not a failure. Read timelines of not-started runs too, because a run held at its first stage has that status.

**Watch pass:** active PRs, pending approvals (both calls) and active runs, plus the timeline and environment for new approvals only.
**Detail pass:** policies, threads and work items for each PR, and timelines for each run.

**Cache lifetimes:** policies 60 s and threads 90 s, both only for the same source commit; work items 5 min; timelines 30 s; environments 5 min. Drop entries for PRs that are gone.

**Rate limit:** 200 throughput units per user in any 5 minutes, shared with the user's own browsing. Use `Retry-After`, `X-RateLimit-Remaining` and `X-RateLimit-Reset`.

**Listing organizations** with an Entra token: `GET https://app.vssps.visualstudio.com/_apis/profile/profiles/me?api-version=7.1`, then `GET https://app.vssps.visualstudio.com/_apis/accounts?memberId={id}&api-version=7.1` (`value[].accountName`). A PAT for one organization probably can't do this, so keep URL entry.

**Links**
- PR: `https://dev.azure.com/{org}/{project}/_git/{repo}/pullrequest/{id}`
- Run: `https://dev.azure.com/{org}/{project}/_build/results?buildId={id}`
- Work item: `https://dev.azure.com/{org}/{project}/_workitems/edit/{id}`

## 4. Can I act on this approval?

Yes when the approval is `pending`, I'm not in `blockedApprovers`, and either:

- a step that is itself `pending` is assigned to me or one of my groups, or
- its id is in the "assigned to me" list and no step assigned to me is already decided.

Step statuses include `uninitiated`, which should cover approvers in a sequence whose turn hasn't come. *Check* on a real approval with several approvers, and see whether `permissions` gives a more direct answer.

## 5. Writes

**Approve a PR**
1. `GET {base}/git/pullrequests/{id}?api-version=7.1`. If `status` is not `active`, stop: "That PR is not active any more".
2. If `lastMergeSourceCommit` isn't the one read when the dialog opened, ask again. A vote can't name a commit, so ADO won't notice.
3. `PUT {base}/git/repositories/{repoId}/pullRequests/{id}/reviewers/{myId}?api-version=7.1`, body `{"vote":10}`.

**Complete a PR**
1. Read the PR as above. Stop if not active, if a draft, or if `mergeStatus` is not `succeeded`.
2. Read its policies again. Stop if they can't be read, or if any blocking one is not `approved` or `notApplicable`, and name those.
3. `PATCH {base}/git/repositories/{repoId}/pullRequests/{id}?api-version=7.1`:

```json
{
  "status": "completed",
  "lastMergeSourceCommit": { "commitId": "<from step 1>" },
  "completionOptions": {
    "mergeStrategy": "...", "deleteSourceBranch": false,
    "transitionWorkItems": false, "bypassPolicy": false
  }
}
```

The commit id makes ADO refuse if someone pushed in between. `bypassPolicy` is always false. The other options are worked out below. Completion may finish after the request returns, so only a later read proves it.

*Completion options, in order:*
1. **Promotion pair** configured for this source and target: `noFastForward`, and keep the source. This overrides the PR's own options.
2. Otherwise the PR's own `mergeStrategy`, `deleteSourceBranch` and `transitionWorkItems`, where set.
3. No strategy yet: use the target's merge-strategy policy. `GET {base}/policy/configurations?repositoryId={repoId}&refName={encoded ref}&api-version=7.1`. Keep enabled ones with `type.id == "fa4e907d-c16b-4a4c-9dfa-4916e5d171ab"` (ADO's built-in type). The list can include other repositories' policies, so keep only those with a `settings.scope` entry matching this repository (or none) and this branch (`Exact`, or `Prefix`). Pick the first allowed of: `allowSquash` → `squash`, `allowNoFastForward` → `noFastForward`, `allowRebase` → `rebase`, `allowRebaseMerge` → `rebaseMerge`. With no policy, `squash`.
4. Still no delete or work-item setting: use the configured rules (both default to no).
5. **Never** delete a protected branch.

**Approve or reject a gate**
1. Read pending approvals again. If the read fails, stop.
2. Find one with this approval id **and** this build id. If none: "That approval is not waiting on this run any more".
3. If I can't act on it: "You can't act on this approval. It waits on: {names}".
4. `PATCH {base}/pipelines/approvals?api-version=7.1-preview.1`, body an **array**: `[{"approvalId":"...","status":"approved","comment":"..."}]`, or `"rejected"`.

## 6. Fake ADO server for tests

Run an in-process HTTP server on 127.0.0.1 and make the ADO base URLs injectable, in tests only. Record every request so a test can assert that *nothing* was written. Starting fixture:

```json
{
  "me": { "id": "me-id", "providerDisplayName": "Test Person", "descriptor": "aad.me" },
  "memberOf": ["vssgp.ok"],
  "prs": [
    { "id": 101, "repo": "r1", "source": "feature/a", "target": "dev", "author": "other-id" },
    { "id": 102, "repo": "r1", "source": "feature/b", "target": "dev", "author": "me-id" },
    { "id": 103, "repo": "r1", "source": "feature/c", "target": "dev", "author": "other-id", "note": "blocking build policy rejected, buildId 7001" },
    { "id": 104, "repo": "r1", "source": "feature/d", "target": "dev", "author": "other-id",
      "completionOptions": { "bypassPolicy": true, "transitionWorkItems": true, "mergeStrategy": "squash", "deleteSourceBranch": false } },
    { "id": 105, "repo": "r2", "source": "feature/e", "target": "dev", "author": "other-id", "note": "target allows noFastForward only; the policy list also returns r1's squash policy" },
    { "id": 108, "repo": "r1", "source": "dev", "target": "test", "author": "other-id" },
    { "id": 110, "repo": "r1", "source": "test", "target": "main", "author": "other-id", "completionOptions": { "mergeStrategy": "squash" } },
    { "id": 111, "repo": "r1", "source": "feature/f", "target": "dev", "author": "other-id", "note": "no policies at all" }
  ],
  "approvals": [
    { "id": "11111111-1111-4111-8111-111111111111", "buildId": 5001, "approver": { "id": "me-id" }, "stage": "Deploy to production", "environment": "Production" },
    { "id": "22222222-2222-4222-8222-222222222222", "buildId": 5002, "approver": { "id": "other-id", "descriptor": "aad.other", "displayName": "Pat Other" } },
    { "id": "33333333-3333-4333-8333-333333333333", "buildId": 5003, "approver": { "id": "grp-ok", "descriptor": "vssgp.ok", "displayName": "Release approvers" } },
    { "id": "44444444-4444-4444-8444-444444444444", "buildId": 5004, "approver": { "id": "grp-no", "descriptor": "vssgp.no", "displayName": "Other group" } }
  ],
  "builds": [
    { "id": 5001, "status": "inProgress" },
    { "id": 5005, "status": "inProgress", "note": "stage 'Test' failed, stage 'Build' still running" },
    { "id": 5006, "status": "notStarted" }
  ]
}
```

This is shorthand: expand it into ADO's real response shapes using the fields in section 3. Example timeline for build 5001:

```json
{ "records": [
  { "id": "d1", "type": "Stage", "name": "Deploy to production", "state": "pending" },
  { "id": "c1", "type": "Checkpoint", "parentId": "d1" },
  { "id": "11111111-1111-4111-8111-111111111111", "type": "Checkpoint.Approval", "parentId": "c1" }
] }
```

**Changes to make when expanding this fixture**
- Give people and groups both descriptor styles. `memberOf` returns only the old style, so a test fails if the app compares styles directly.
- The original panel always sent `transitionWorkItems` as false. Now PR 104 should send it as **true**, from its own options, with `bypassPolicy` still false.
- PRs 108 and 110 need the promotion pairs `dev → test` and `test → main` configured, since none are set by default.
- Add: a group reviewer with and without a vote, a PR I rejected before and after a new commit, a sequential approval, and a second organization.

## 7. Check on a real organization

Reads only, during milestone 1:

1. Which descriptor style and ids appear on team reviewers, approvers and `memberOf`.
2. Whether a group's vote changes when a member approves.
3. Step statuses and `permissions` on an approval with several approvers.
4. `connectionData` and group membership with a PAT.
5. Whether blocking policies without a build, such as minimum reviewers, report `queued` while unmet.
6. What the PR list returns for `completionOptions`, and which options are missing when nobody set them.

## 8. Documentation

- Approvals: https://learn.microsoft.com/en-us/rest/api/azure/devops/approvalsandchecks/approvals/query?view=azure-devops-rest-7.1
- Pull requests: https://learn.microsoft.com/en-us/rest/api/azure/devops/git/pull-requests/update?view=azure-devops-rest-7.1
- Policy evaluations: https://learn.microsoft.com/en-us/rest/api/azure/devops/policy/evaluations/list?view=azure-devops-rest-7.1
- Rate limits: https://learn.microsoft.com/en-us/azure/devops/integrate/concepts/rate-limits?view=azure-devops
- Entra sign-in for ADO: https://learn.microsoft.com/en-us/azure/devops/integrate/get-started/authentication/entra-oauth?view=azure-devops
- Identities: https://learn.microsoft.com/en-us/rest/api/azure/devops/ims/identities/read-identities?view=azure-devops-rest-7.1
- Reviewers: https://learn.microsoft.com/en-us/rest/api/azure/devops/git/pull-request-reviewers/create-pull-request-reviewer?view=azure-devops-rest-7.1
- Azure CLI tokens: https://learn.microsoft.com/en-us/cli/azure/account?view=azure-cli-latest
- Windows notification activation: https://learn.microsoft.com/en-us/windows/apps/design/shell/tiles-and-notifications/send-local-toast-other-apps
- Tauri notifications: https://v2.tauri.app/plugin/notification/
