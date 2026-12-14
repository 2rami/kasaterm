# Privacy Policy

**Draft for legal review · Effective date pending**

This policy describes how KASA Terminal for desktop and mobile, KasaLauncher, and the optional features listed below handle personal data when you use a KASA Account. The Korean version is authoritative.

## 1. Account, profile and devices

- **Sign-in.** When you sign in with a username and password, KASA verifies your credentials and stores a salted password hash. For Google sign-in, KASA checks the issuer, subject identifier (`sub`), email address and verification status from a signed ID token. For GitHub sign-in, KASA checks your numeric user ID and username. KASA uses available provider picture URLs to show linked profiles or let you select one as your avatar. KASA stores linked provider identifiers and display information, the signup method and time, and your verified email address as the display name when you register with Google.
- **Google data.** KASA requests `openid email profile` to provide sign-in, account linking, profile display and account security. KASA does not use Google email addresses or profile picture URLs for advertising, data sales or AI model training. KASA does not request access to Gmail messages, attachments or contacts. KASA uses Google and GitHub tokens for the sign-in exchange and does not keep them in the sign-in records. See Section 3 for separate GitHub App permissions.
- **Profile.** If you choose a nickname or upload or import an avatar, KASA saves it to display your account profile.
- **Device registration and security.** KASA records the device type (desktop, phone or launcher), label, device or machine identifier, registration, last access and revocation times, and a hash of the KASA device token. KASA can process machine aliases and KasaNet node identifiers for connectivity. KASA uses IP addresses to establish connections and limit login attempts. Section 5 leaves operating access and security log retention open for confirmation.
- **Operational usage.** KASA aggregates connection duration, bytes transferred in both directions, relay request counts and last access per account. Authorized operators can see signup information, linked sign-in methods, device counts and usage. These counters do not contain conversation or screen contents.

## 2. Device connectivity and optional sync

- **Remote use.** Commands, terminal and screen data, conversations, files or links, and approval requests and responses can pass between registered devices directly or through the relay. Features that keep copies are described below.
- **Account settings.** KASA stores common settings such as appearance, the bottom bar and device names, as well as agent account lists. If you enable agent login sync, the relay seals and stores credentials such as Claude or Codex access and refresh tokens and the account metadata needed to refresh them. KASA uses these for your registered devices and to refresh tokens with the provider.
- **Browser sync.** If enabled, KASA stores encrypted copies of the website login vault, browser bookmarks, tabs and supported settings and delivers them to your other devices. The relay does not hold the key to decrypt those copies.
- **Conversation archives and room sharing.** If enabled, conversation archives store raw agent conversation records and information used to restore them, including titles, times, and source device and path. When you share a room, KASA stores the snapshot and attachments so the recipient can retrieve them. Copies saved by a recipient or on another device may remain there.
- **Workspace Assistant.** If you use this feature, KASA stores prompts, replies, projects, tasks and verification results under your account. KASA seals the model API key on the server and sends the conversation or task context needed to generate an answer to the model service.
- **Launcher.** Launchers linked to the account transmit app names, versions and status, update requests, and progress. The server handles current status and queued commands in memory.
- **Feedback.** KASA uses the feedback and optional diagnostic information you submit to investigate issues and respond. Feedback routed through Discord is delivered to the operator via Discord.

## 3. GitHub App pull request workflows

If you connect the optional GitHub App, it handles pull requests in selected repositories with read/write access to Pull requests, read access to Contents and read access to basic repository metadata. KASA encrypts and stores the GitHub user ID and username, access and refresh tokens and expiration times. Pending requests seal the repository, branches, title, body and draft flag until approval. Pending requests expire after 24 hours. When approved, KASA sends the details to GitHub to create the pull request. Audit records contain the account and device, time, action, repository and branch summary, and outcome. Disconnecting deletes the connection credentials and pending requests from KASA and requests revocation from GitHub. You can also manage the connection in GitHub.

## 4. Phone notifications, app installation and external services

- **Apple APNs.** If phone notifications are enabled, the relay registers a push token. Apple can receive the notification title, message, type, device and pane identifiers, sender, link and attachment URL where applicable for delivery to your phone. Cached avatar images are eligible for cleanup 30 days after last use. Remote approvals use public approval-key information and request and decision records. You can disable notifications in phone settings.
- **Apple app installation.** When you request Ad Hoc enrollment, the installation service processes the unique device identifier (UDID), device name and other registration details. Apple receives the details needed to register the device for installation.
- **Sign-in and integrations.** Google and GitHub process OAuth request data and browser connection information during sign-in and consent. Optional GitHub App and agent login sync communicate with their respective providers. Those providers govern their own processing under their privacy policies.
- **Hosting, processors, disclosures and international transfers.** The relay runs on a server in Seoul. Cloudflare Pages serves the public document site and processes web requests. Applicable recipient entities and contacts, destination countries, method and timing, legal basis, purpose and retention, how to refuse and the effect of refusal, and processor and third-party roles `________________`

## 5. Retention, deletion and your rights

| Category | Retention and deletion |
| --- | --- |
| Account, profile, connected devices and integrations | `________________` |
| Synced data, conversation archives and shared content | `________________` |
| Usage, access, security, approval and integration audit records | `________________` |
| Support, diagnostics, enrollment and backups | `________________` |
| Deletion from live systems and backups after account closure and legal exceptions | `________________` |

OAuth requests and signup or linking choices expire after up to 10 minutes. One-time app return codes expire two minutes after issue. Temporary OAuth and administrator session cookies support authentication and session security. KASA uses encrypted transport, restricted server file permissions, access checks and encryption for certain credentials. Final deletion methods and any categories kept under a legal obligation, with their legal basis `________________`

Subject to applicable law, you can request access, correction, deletion, restriction of processing, or withdrawal of consent. You can edit your profile and disable supported integrations, devices and sync features in the apps. Account closure and privacy request procedure `________________`

Child account and legal guardian procedure, if applicable `________________`. KASA will post changes and their effective dates on this page.

## Operator details

- Data controller `________________`
- Business details and address, if applicable `________________`
- Privacy officer and contact for access and other rights requests `________________`
- Effective date `________________`
