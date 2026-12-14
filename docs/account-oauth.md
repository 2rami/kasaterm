# Google and GitHub account login

OAuth is disabled until the relay administrator registers provider applications and supplies server-only configuration. No provider client secret or provider access/refresh token is stored in a desktop app, mobile app, account settings, or the identity database.

## Registration

1. In [Google Auth Platform](https://console.cloud.google.com/auth/clients), create or edit the **Web application** client. Register each public origin's exact `/relay/oauth/google/callback` URI on the same client.
2. In [GitHub Developer settings](https://github.com/settings/applications/new), register an **OAuth App** for each public sign-in origin. Use that origin as the homepage and its exact `/relay/oauth/github/callback` URI as the redirect URI. If the relay also offers GitHub work permissions, register both callback URLs on the existing **GitHub App** so current installations and refresh tokens continue to work.
3. Configure the private relay service environment.

   | Configuration | Environment variables |
   |---|---|
   | Original HTTPS origin | `KASA_OAUTH_PUBLIC_ORIGIN` |
   | Google credentials shared by both origins | `KASA_OAUTH_GOOGLE_CLIENT_ID`, `KASA_OAUTH_GOOGLE_CLIENT_SECRET` |
   | Original GitHub OAuth App | `KASA_OAUTH_GITHUB_CLIENT_ID`, `KASA_OAUTH_GITHUB_CLIENT_SECRET` |
   | Optional second HTTPS origin | `KASA_OAUTH_SECONDARY_ORIGIN` |
   | Second GitHub OAuth App | `KASA_OAUTH_SECONDARY_GITHUB_CLIENT_ID`, `KASA_OAUTH_SECONDARY_GITHUB_CLIENT_SECRET` |

   An origin has no path, query, credentials or custom port. With only the original settings, the relay keeps its single-origin behavior. In the dual-origin setup, browser requests select an origin from the configured list by the HTTP Host header. The typed confirmation form and provider callback must use the origin chosen at start. Numeric GitHub user IDs and verified Google subjects still identify the same accounts across both origins.
4. Register the callbacks before upgrading the relay. Check `GET /relay/oauth/providers` and complete both provider flows on each origin. The [Seoul deployment runbook](seoul-gateway.md#새-도메인-2026-11-23) describes the production migration order.
5. Initially sign in with the existing KASA account/password, then choose **Google 연결** or **GitHub 연결** in device-account settings. Current apps use the redirect login below and go straight to the provider; older apps still get a browser page that names the requesting device and asks for the verification code displayed only in that KASA app. Future devices can use that provider's login button.

### First sign-in with an identity no account has yet

Clients that see `"choose_account": true` in `GET /relay/oauth/providers` send `choose: true` with a non-link `oauth/start`. When the provider identity is not linked to any account, the gateway then neither creates an account nor refuses: the completed poll or token redemption returns `{"status":"choose","ticket":…,"provider":…,"display":…,"signup_enabled":…}` instead of a device credential. The ticket goes only to the device that proved the sign-in (PKCE verifier or poll capability), lives ten minutes and holds the verified identity server-side.

- `POST /relay/oauth/signup {ticket}` creates an OAuth account (only when sign-up is enabled; otherwise `403 signup_disabled`) and returns the usual `complete` body.
- `POST /relay/oauth/claim {ticket, account, password}` links the identity to an existing password account after checking its password once, then returns `complete` for that account. It shares the password login's per-account lockout and per-IP limit. A wrong password returns `401 bad_credentials` and keeps the ticket; five wrong passwords end it. An identity already linked elsewhere returns `409 already_linked`.
- Each ticket is spent by its first successful answer. Afterwards the provider alone signs in to that account on any device. Email addresses never select the account — the person names it and proves it.
- Clients that omit `choose` keep the earlier behavior (`KASA_OAUTH_ALLOW_SIGNUP` decides between a new account and `account_not_linked`), so older apps are unaffected.

Desktop `relay.account` adds `oauth_signup {flow_id}` and `oauth_claim {flow_id, account, password}`; `oauth_poll` reports `choose` with only `provider`, `display` and `signup_enabled` — the ticket stays in process memory. Both apps lead the signed-out page with the Google·GitHub buttons and keep the ID/password form under 「다른 방법」.

New OAuth-only accounts are **not** created by default. `KASA_OAUTH_ALLOW_SIGNUP=1` explicitly enables public sign-up for successfully verified provider identities. Enabling this is an administrator policy choice, not a build default. Otherwise an unlinked identity receives `account_not_linked`. Do not enable public registration merely to test the buttons.

## Identity and security contract

- Google identities use the verified Google issuer and `sub`; GitHub identities use GitHub's numeric user `id`. The provider namespace is part of the identity key. Email addresses and usernames are not identity keys and never trigger account merging.
- Linking requires an active KASA device credential at start and completion. The original account, device and credential hash remain bound to the request. Revocation, a conflicting existing link, disabled accounts, or another identity cannot transfer a link.
- Two flows protect against a forwarded login link (someone else's request completed in your browser):
  - **Redirect login** (RFC 8252 + PKCE S256): the app supplies its own redirect URI and `code_challenge`. The result never goes back to whoever started the request; the browser that finished the provider login is sent to the redirect URI with a one-time code, and only the holder of the matching `code_verifier` can redeem it. A forwarded link therefore delivers the code to the victim's own device, where the requester's verifier does not exist. Redirect URIs are limited to an any-port loopback IP literal (`http://127.0.0.1:<port>/…`, `http://[::1]:<port>/…`; never `localhost`) or the first-party app schemes `kasaterm:` and `nachochat:`, without query, fragment or userinfo. Codes are single-use, expire 120 seconds after issue, and are spent by the first redemption attempt even when the verifier or redirect URI is wrong. Redirect requests cannot be polled or cancelled with a capability. Limitation: another OS user on the same computer can listen on a loopback port; KASA desktops are assumed single-user.
  - **Typed-code confirmation** (requests without `redirect_uri`, kept for older apps): GET only prepares a browser session and displays the requesting device; it never approves login. A same-origin POST must provide that session's CSRF token, secure cookie and the app-only verification code before the provider authorization URL is released. Five incorrect codes terminate the request. Device labels are untrusted and escaped.
- Authorization-code flows use a 256-bit random state, an HttpOnly/Secure/SameSite=Lax browser cookie, PKCE S256, ten-minute expiry, and single-use callback/poll consumption. Google ID tokens additionally require RS256 verification against Google's fixed JWKS endpoint, issuer, audience, nonce, expiry, issued-at and verified email checks.
- The relay uses fixed provider endpoints and binds each browser attempt to a configured callback origin. Provider discovery and user information use fixed URLs. HTTP clients refuse redirects and have bounded response sizes and deadlines. Errors never reflect provider token responses.
- Browser callbacks only show completion text. KASA device tokens are returned once to the separately authenticated poll capability, bound to provider, device kind and machine ID. All responses are `no-store`. Confirmation HTML uses `same-origin` referrer policy so its POST retains a valid Origin without sending its URL cross-origin; callbacks, redirects and JSON responses use `no-referrer`.
- The server stores provider identity/account mappings in `relay-oauth-identities.json` next to the gateway state, with private file permissions and atomic replacement. No provider credentials are written there. Existing password accounts, device records, settings sync and agent-account catalogs remain separate and supported. Unreadable identity storage disables OAuth instead of overwriting it.
- A desktop login attempt is bound to the local credential epoch and gateway. Logout, cancellation, a newer attempt or a changed account prevents an old response from saving over the new state. Credentials and poll capabilities are absent from render snapshots.
- OAuth token issuance never automatically revokes existing device credentials. Losing the poll response, failing to save the new credential, or rejecting a late OAuth result therefore cannot destroy a newer password login. Unused or older credentials remain visible through the existing device list and can be explicitly revoked. This does not change the legacy password-login replacement behavior.

## Relay administration page

`GET /relay/admin` lists who signed up and roughly how they use the relay. It is disabled (404) unless the private relay environment sets `KASA_RELAY_ADMINS` to a comma-separated list of relay account names. Request bodies, cookies and headers cannot designate an administrator.

- Sign-in reuses the provider flow: `POST /relay/admin/login/{provider}` (same-origin form) starts a request with a 256-bit state, a state cookie and PKCE S256, and the shared callback finishes it. The browser that starts the request also receives the result, so no app verification code is involved. The identity must already be linked to a listed account; this flow never creates an account or a device credential, and unknown identities receive the same refusal as non-administrators.
- A successful sign-in sets `__Secure-kasa_admin` (HttpOnly, Secure, SameSite=Lax, `Path=/relay/admin`, two hours). The relay keeps only its SHA-256 in memory, so a restart signs administrators out. Every request re-checks the listing and account state; disabling the account ends access immediately. `POST /relay/admin/logout` requires the same origin.
- Each row shows the account name, display name, sign-up route (`google`, `github` or `password`) and time, linked login methods, active desktop/phone device counts, current desktop connections, last access, and approximate usage. `GET /relay/admin/accounts` returns the same rows as JSON. Responses are `no-store`, framing is denied and forms may only post to the relay and the fixed providers.
- Usage counts uplink connection time, uplink frame bytes in both directions and relayed request count per account in `relay-usage.json` (private permissions, written every five minutes and on disconnect). Phone traffic through an account device is counted on that device. Request and response contents, including conversations and screens, are never stored or shown.
- To designate the operator: add `KASA_RELAY_ADMINS` to the relay service environment, reload the service, then link Google or GitHub to that account from the app before signing in.

## Display names

OAuth sign-up records the provider, sign-up time and a display name in the identity file: the verified Google email or the GitHub login. It is display-only and never an identity key or merge criterion. Signing in again with the sign-up provider refreshes it; a later linked provider does not rename the account. Password accounts keep their chosen name.

`/relay/whoami`, `/relay/devices`, the uplink welcome and the OAuth `complete` response carry `display_name`. The desktop account screen shows it instead of the `oauth_<hex>` account name. A nickname the person set (below) wins over the provider name.

## Profile

`/relay/profile` holds what the account looks like and how the person signs in. The account comes only from the device bearer; no body names an account.

- `GET /relay/profile` returns `login` (the ID typed at the password login, `null` for accounts created by Google·GitHub), `has_password`, `nickname`, `display_name`, `avatar` and `identities`. `identities` lists the logins linked to this account, Google first, each with `provider`, `display` (verified email or GitHub login) and `picture`. Each sign-in, link or connect records that label in the identity file; a login linked before labels existed takes the display of the work connection with the same provider identity, and a GitHub login's picture follows from its numeric id.
- `avatar` is `{"source":"upload","rev":…}` for a picture the person uploaded, otherwise `{"source":"google"|"github","url":…}`, otherwise `null`. Order: the upload, the provider the person picked, Google, GitHub. Provider picture URLs are kept only for `avatars.githubusercontent.com` and `lh3.googleusercontent.com` over HTTPS; clients fetch them directly. Google sign-in asks for `profile` along with `openid email` so the ID token carries `picture`.
- `PATCH /relay/profile` takes `nickname` (trimmed, control characters dropped, up to 40 characters, empty clears it) and `avatar` (`google`, `github` or `auto`; picking one deletes the upload).
- `PUT /relay/profile/avatar` stores one PNG, JPEG or WebP (checked by its first bytes, up to 512 KB; apps send a 256 px square). `GET` returns it with `cache-control: private, no-cache`; `DELETE` removes it. Uploads live in `relay-avatars/` (0700) under a hash of the account name, nicknames in `relay-profiles.json` (0600).
- `POST /relay/profile/login` (`password`, `login`) changes the login ID; `POST /relay/profile/password` (`password`, `new_password`, at least 8 characters) changes the password. Both check the current password under the login lockout. The account key stays the same — device records, OAuth links, account sync and the sealed connection store keep using it — so devices stay signed in. The new ID is stored as `login` on the account in `relay-accounts.json`. The old ID no longer signs in and is not released: another account cannot take it, because the key with that name still exists. Changing back to the key name clears `login`. `kasa-relay account add` refuses a name in use as someone's login ID; `list` shows it.
- Desktop `relay.account` operations are `profile`, `profile_update`, `avatar_remove`, `login_change` and `password_change`; the settings screen uploads the picture through `kasa_device::device_auth::profile::upload`. A changed nickname is written to the device credential and the connection status at once so the account menu and status bar follow without reconnecting.

## Account deletion

A profile served by the SQLite gateway includes `can_delete: true`. On desktop and phone,
open account settings and select **계정 삭제**. Password accounts confirm the current password.
OAuth-only accounts confirm the permanent deletion in the app.

- `POST /relay/profile/delete` accepts `confirm: true`, a random UUIDv4 `receipt`,
  and `password` for a password account. The gateway derives the account from the signed-in
  device. A successful request immediately blocks its device sessions and queues durable work.
- `GET /relay/profile/delete/status` accepts the receipt in the `x-kasa-deletion-receipt` header.
  It returns HTTP 202 with `pending` or HTTP 200 with `complete`. Keep the receipt private
  and reuse it to check a request whose response was interrupted.

The cleanup removes linked sign-in identities, profiles, device records, provider grants,
sealed connections and account sync data. It also clears account-owned conversation archives,
shared publications and their server-side forks. The worker resumes pending requests after a
restart. The completed audit record keeps the hashed receipt, timestamps and the number of
unconfirmed provider revocations.

## Password recovery

Password accounts can register a recovery address in account settings. The gateway checks
the current password, sends a verification link and keeps the previous address until the new
one is verified. OAuth-only accounts use the recovery process of their login provider.

The **비밀번호 찾기** action on mobile and desktop opens `/relay/recovery`. Enter the login ID
to request a message at its verified address. The public response is the same for all IDs.
Verification links expire in 30 minutes and password reset links in 15 minutes. The link
secret is carried in the browser fragment and submitted in a same-origin POST. The database
keeps its digest. Resetting consumes the link, changes the password and revokes the account's
device credentials in one transaction.

The SQLite gateway enables sending when `KASA_RESEND_API_KEY` is configured.
`KASA_RECOVERY_FROM` defaults to `accounts@auth.kasa.page` and `KASA_RECOVERY_ORIGIN` to
`https://kasaterm.kasa.page`. Store the sending key in the private relay environment file and
use a verified sender with link tracking disabled. [Resend domain setup](https://resend.com/docs/dashboard/domains/introduction)

## Sign in with Apple

The Services ID `page.kasa.kasaterm.signin` is grouped with the primary KASATERM
App ID `com.debimarlene.kasaterm`. It registers the Apple callback at
`https://kasaterm.kasa.page/relay/oauth/apple/callback` and at the equivalent
legacy host. Apple's form POST callback is bound to the browser's state cookie
and a nonce. The app still redeems its one-time KASA result using PKCE.

The SQLite gateway reads `KASA_OAUTH_APPLE_CLIENT_ID`, `KASA_OAUTH_APPLE_APP_ID`,
`KASA_OAUTH_APPLE_TEAM_ID`, `KASA_OAUTH_APPLE_KEY_ID` and
`KASA_OAUTH_APPLE_KEY_PATH`. Keep the private key in a service-owned mode 0600
file outside the repository. Apple identity is keyed by its signed subject.
Refresh tokens are sealed in the gateway's `apple-signin/` folder for revocation
when the user deletes their account.

The primary App ID sends notifications to
`https://kasaterm.kasa.page/relay/oauth/apple/notifications`. Signed revocation
events end active device sessions. A permanent Apple Account deletion starts
KASA account cleanup when Apple was its only login. Future iOS signing uses an
updated provisioning profile containing the Sign in with Apple entitlement.
[Apple Developer web configuration](https://developer.apple.com/help/account/capabilities/configure-sign-in-with-apple-for-the-web/)

## Client API

- `GET /relay/oauth/providers` returns public provider availability, whether new sign-up is allowed, and `redirect_login: true` when the relay supports redirect login. Clients use the typed-code flow against relays without it.
- `POST /relay/oauth/start` accepts `provider`, `kind` (`desktop`, `phone` or `launcher`; a `launcher` credential only reaches `/relay/launcher/*`, `whoami` and `logout`, see `crates/kasa-gateway/src/gateway_launcher.rs`), `machine_id`, `label`, and optional `link`. Linking also requires the existing device's bearer token.
  - Redirect login adds `code_challenge` (base64url SHA-256 of the verifier, 43 characters), `code_challenge_method: "S256"`, `redirect_uri`, and optional `state` (up to 128 characters of `[A-Za-z0-9-._~]`). The verifier is 43–128 characters of the same set; send 32 random bytes as unpadded base64url. It returns `authorization_url`, `request_id` and `expires_in` only. A partial set of these fields is `invalid_request`; an unlisted redirect is `invalid_redirect_uri`.
  - Without them it returns `authorization_url`, `request_id`, `poll_token`, `user_code`, and `expires_in`.
- Open `authorization_url` (always the relay's own `/relay/oauth/authorize/{request_id}`) in the system browser or the platform's authentication session, never an embedded credential form.
  - Redirect login: GET binds that browser with the state cookie and sends it straight to the provider. Opening it again rebinds to the newest browser until the provider returns. After the provider callback the relay answers `303` to `redirect_uri?code=…&state=…`, or `redirect_uri?error=access_denied|server_error&state=…`. Check `state`, then `POST /relay/oauth/token` with `code`, `code_verifier` and `redirect_uri`. Failure is `400 invalid_grant`; success is the same body as a completed poll.
  - Typed-code flow: display `user_code` in the requesting app. The browser asks the user to enter that code, then POSTs it with its CSRF/session binding to the same URL. GET and incorrect/missing confirmation never redirect to the provider.
- `POST /relay/oauth/poll` and `/relay/oauth/cancel` (typed-code flow only) accept `request_id`, `poll_token`, `provider`, `kind`, and `machine_id`. Poll returns `pending`, `linked`, or `complete`; only `complete` carries the KASA device credential.
- Desktop `relay.account` operations are `oauth_providers`, `oauth_start`, `oauth_poll`, and `oauth_cancel`. Against a redirect-capable relay, `oauth_start` binds a one-shot listener on `127.0.0.1:<random port>/oauth/callback`, keeps the verifier in process memory and exposes only `authorization_url` and `flow_id` (no `user_code`). `oauth_poll` reports `pending` until the listener receives a callback carrying its own `state`, then redeems the code. Other visits to the listener get 404 and do not end the attempt. Older relays keep the typed-code behavior, where the start operation keeps the poll capability in process memory and also exposes `user_code`. Poll/cancel require that same `flow_id`.

- The phone app (`mobile/lib/screens/oauth_sheet.dart`) uses the same flow with `kind: "phone"`. Its `machine_id` is a random 32-hex installation ID kept in the Keychain (`ConnectionStore.installId`); it survives logout so a later link request matches that phone's login. The login screen shows a button for each enabled provider and warns when sign-up is open that a first-time identity becomes a new account. Settings offers **Google 연결**/**GitHub 연결** for the logged-in account. On iOS against a redirect-capable relay it uses redirect login with `redirect_uri: "kasaterm://oauth"` through `ASWebAuthenticationSession` (`AppDelegate.swift`, channel `kasaterm/web_auth`, non-ephemeral so the Safari provider session is reused). Closing that window closes the sheet without changes. Otherwise the sheet copies the user code to the clipboard, opens the confirmation page in Safari (not an in-app view), polls every two seconds and immediately on return to the app, and cancels the request when dismissed. The start response must name the matching request path on the selected relay. The desktop and phone also accept the other official KASA origin and can use a saved credential with either official origin. Custom gateways keep their own credential and authorization URL scope.

A cold relay restart cancels pending browser attempts; durable identity links survive.

## Verification

Tests use a local provider mock and an ephemeral, locally generated RS256 fixture whose private key was discarded. They cover redirect login end to end over HTTP (no code page; a code redeemed with the wrong verifier, wrong redirect URI, after 120 seconds or a second time is refused; unlisted redirect URIs are refused; redirect requests cannot be polled), the desktop loopback listener ignoring visits without its state, required POST device confirmation, wrong Origin/CSRF/cookie/code and code attempt limits; invalid/missing state and cookies, replay, expired/cancelled requests, provider/device/capability mismatches, revoked-device links, cross-account conflicts, provider-ID collisions, disabled sign-up, damaged storage, safe headers, redirect rejection, JWT signature/claim tampering, and local account/gateway races. Late OAuth completion, lost responses and both client/server save failures must preserve existing credentials. No real provider credentials are used by tests.

Primary references: [Google OpenID Connect](https://developers.google.com/identity/openid-connect/openid-connect), [GitHub OAuth authorization](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps).
