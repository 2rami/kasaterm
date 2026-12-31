# Privacy Policy

**Effective December 14, 2026**

This policy describes how KASA Terminal for desktop and mobile, KasaLauncher, and the optional features listed below handle personal data when you use a KASA Account. The Korean version is authoritative.

## 1. Account, profile and devices

- **Sign-in.** When you sign in with a username and password, KASA verifies your credentials and stores a salted password hash. For Google sign-in, KASA checks the issuer, subject identifier (`sub`), email address and verification status from a signed ID token. For GitHub sign-in, KASA checks your numeric user ID and username. For Sign in with Apple, KASA receives your Apple user identifier (`sub`) and, if Apple has verified it, your email address, which may be a private relay address. KASA does not store the name Apple sends and keeps only an encrypted refresh token so it can revoke the Apple connection when you close your account. KASA uses available provider picture URLs to show linked profiles or let you select one as your avatar. KASA stores linked provider identifiers and display information, the signup method and time, and your verified email address as the display name when you register with Google.
- **Google data.** KASA requests `openid email profile` to provide sign-in, account linking, profile display and account security. KASA does not use Google email addresses or profile picture URLs for advertising, data sales or AI model training. KASA does not request access to Gmail messages, attachments or contacts. KASA uses Google and GitHub tokens for the sign-in exchange and does not keep them in the sign-in records. See Section 3 for separate GitHub App permissions.
- **Recovery email.** If you register an email address for password recovery, KASA stores it until you close your account. Verification links (valid for 30 minutes) and reset links (valid for 15 minutes) are sent through the email service Resend. KASA stores only a hash of each link token, and each link works once. Resetting your password signs out all of your linked devices.
- **Profile.** If you choose a nickname or upload or import an avatar, KASA saves it to display your account profile.
- **Device registration and security.** KASA records the device type (desktop, phone or launcher), label, device or machine identifier, registration, last access and revocation times, and a hash of the KASA device token. For connectivity, KASA stores machine aliases, KasaNet node identifiers, the connection addresses each device reports (public and private IP addresses and ports), signed records of which device approved or removed another, and the device you chose as your home base. Connection addresses are deleted when you sign out or remove the device. KASA uses IP addresses to establish connections and limit login attempts, and failed sign-in records include the account and IP address. Section 5 lists retention periods.
- **Operational usage.** KASA aggregates connection duration, bytes transferred in both directions, relay request counts and last access per account. Authorized operators can see signup information, linked sign-in methods, device counts and usage. These counters do not contain conversation or screen contents.

## 2. Device connectivity and optional sync

- **Remote use.** Commands, terminal and screen data, conversations, files or links, and approval requests and responses can pass between registered devices directly or through the relay. Features that keep copies are described below.
- **Account settings.** KASA stores common settings such as appearance, the bottom bar and device names, as well as agent account lists. If you enable agent login sync, the relay seals and stores credentials such as Claude or Codex access and refresh tokens and the account metadata needed to refresh them. KASA uses these for your registered devices and to refresh tokens with the provider.
- **Browser sync.** If enabled, KASA stores encrypted copies of the website login vault, browser bookmarks, tabs and supported settings and delivers them to your other devices. So that a new device can take over sync, the relay also holds the decryption key in escrow, which means it is technically able to decrypt those copies. The operator does not open them for any purpose other than providing sync.
- **Conversation archives and room sharing.** If enabled, conversation archives store raw agent conversation records and information used to restore them, including titles, times, and source device and path. When you share a room, KASA stores the snapshot and attachments so the recipient can retrieve them. Copies saved by a recipient or on another device may remain there.
- **Workspace Assistant.** If you use this feature, KASA stores prompts, replies, projects, tasks and verification results under your account. KASA seals the model API key you register on the server and sends the conversation or task context needed to generate an answer to the model gateway OpenGateway.
- **Launcher.** Launchers linked to the account transmit app names, versions and status, update requests, and progress. The server handles current status and queued commands in memory.
- **Feedback.** KASA uses the feedback and optional diagnostics you submit (app version, OS and architecture) to investigate issues and respond. Feedback is not stored on the relay and is delivered to the operator through Discord.

## 3. GitHub App pull request workflows

If you connect the optional GitHub App, it handles pull requests in selected repositories with read/write access to Pull requests, read access to Contents and read access to basic repository metadata. KASA encrypts and stores the GitHub user ID and username, access and refresh tokens and expiration times. Pending requests seal the repository, branches, title, body and draft flag until approval. Pending requests expire after 24 hours. When approved, KASA sends the details to GitHub to create the pull request. Audit records contain the account and device, time, action, repository and branch summary, and outcome. Disconnecting deletes the connection credentials and pending requests from KASA and requests revocation from GitHub. You can also manage the connection in GitHub.

## 4. Phone notifications, app installation and external services

- **Apple APNs.** If phone notifications are enabled, the relay registers a push token. Apple can receive the notification title, message, type, device and pane identifiers, sender, link and attachment URL where applicable for delivery to your phone. Cached avatar images are eligible for cleanup 30 days after last use. Remote approvals use public approval-key information and request and decision records, including the requesting device IP and a preview of the request. You can disable notifications in phone settings.
- **Apple app installation.** When you request Ad Hoc enrollment, the installation service processes the unique device identifier (UDID), device name and other registration details. Apple receives the details needed to register the device for installation.
- **Sign-in and integrations.** Google, GitHub and Apple process OAuth request data and browser connection information during sign-in and consent. Optional GitHub App and agent login sync communicate with their respective providers. Those providers govern their own processing under their privacy policies.
- **Hosting, processors and international transfers.** The relay runs on a NAVER Cloud server in Seoul, Republic of Korea. Encrypted backups of the account database and the Ad Hoc installation service run on servers in Korea that the operator manages directly. The services below receive the information needed over the network at the time you use the related feature and keep it under their own privacy policies. International transfers rely on Article 28-8(1)(3) of the Korean Personal Information Protection Act: entrustment or storage needed to perform the contract and disclosed in this policy.

    - **Cloudflare, Inc. (United States)** — kasa.page public site and DNS, forwarding mail to support@kasa.page. Data: Site access data (IP and browser), support emails
    - **Apple Inc. (United States)** — Phone notifications (APNs), Sign in with Apple, Ad Hoc device registration. Data: Push tokens and notification content, Apple sign-in requests, UDID and device name
    - **Resend (United States)** — Sending recovery email verification and password reset messages. Data: Recovery email address, verification and reset links
    - **Discord Inc. (United States)** — Delivering in-app feedback. Data: Feedback text and diagnostics
    - **GitHub, Inc. (United States)** — GitHub sign-in and GitHub App pull request workflows. Data: Sign-in requests, approved pull request details and connection tokens
    - **Anthropic PBC and OpenAI (United States)** — Refreshing logins when agent login sync is enabled. Data: Sign-in credentials for those services
    - **Sionic AI Inc. (OpenGateway, Republic of Korea)** — Generating Workspace Assistant replies. Data: Conversation and task context
    - **n0 (iroh public relays, Singapore and other locations)** — Relaying connection signals between devices when the Korean relay is unavailable, and carrying the screen of a view link you open. Data: Device IP and encrypted connection signals, plus encrypted screens and conversations for view links

If you do not want a transfer, do not use or turn off the related feature. Only that feature becomes unavailable; other features are unaffected. Visiting kasa.page and emailing support@kasa.page go through Cloudflare.

## 5. Retention, deletion and your rights

| Category | Retention and deletion |
| --- | --- |
| Account, profile, connected devices and integrations | Kept until you close your account, then deleted without a grace period. Revoked device records stay with their revocation time until account closure. To confirm the closure, KASA keeps only a deletion record with the account name removed: a hash of the receipt and the request and completion times. |
| Synced data, conversation archives and shared content | Kept until you delete it or close your account. Turning a feature off does not delete copies already stored. Deleting one conversation removes its body, while its title, working folder and device name remain until account closure. A deleted shared room leaves only its owner and deletion time for 30 days, and copies a recipient saved stay until that recipient deletes them. Share invitations expire after 24 hours by default (7 days at most), and cached notification avatars are cleaned up 30 days after last use. |
| Usage, access, security, approval and integration audit records | Usage totals are kept until account closure. Login rate-limit records exist only in server memory for up to 15 minutes. Approval, GitHub App and agent login sync audit records drop their oldest entries once a file passes 1–2 MB, and your entries are deleted when you close your account. Server system logs, which contain account, device and IP information, are rotated by storage and weekly limits and deleted within about 5 weeks. Port 80 access logs (IP and request) are kept for 14 days. |
| Support, diagnostics, enrollment and backups | Support emails, feedback and attached diagnostics are deleted one year after the request is resolved. Ad Hoc enrollment records (UDID, device name, model, iOS version and IP) are deleted one year after enrollment or on request. The account database is backed up daily with encryption and backups are kept for 30 days. |
| Deletion from live systems and backups after account closure and legal exceptions | Cleanup of live data starts as soon as you close your account and retries until every item is done. Copies in backups are deleted within 30 days, and server system logs within the rotation period above. KASA asks Apple and GitHub to revoke their connections at closure. No data is currently kept under a separate legal retention obligation. |

OAuth requests and signup or linking choices expire after up to 10 minutes. One-time app return codes expire two minutes after issue. Temporary OAuth and administrator session cookies support authentication and session security. KASA uses encrypted transport, restricted server file permissions, access checks and encryption for certain credentials. Electronic files are destroyed by deleting the database rows and files. KASA does not create paper records. If an older backup must be restored, accounts closed in the meantime are deleted again before the data goes back into service.

Subject to applicable law, you can request access, correction, deletion, restriction of processing, or withdrawal of consent. You can edit your profile and disable supported integrations, devices and sync features in the apps. You can close your account directly with Delete account on the account screen of KASA Terminal for desktop or mobile. If you cannot use the app, or to request access, correction, deletion or restriction of processing, email [support@kasa.page](mailto:support@kasa.page) with your username or linked sign-in method. KASA verifies your identity and responds within 10 days.

Children under 14 cannot create a KASA Account. If KASA learns that an account belongs to a child under 14, it deletes that account. KASA will post changes and their effective dates on this page.

## Operator details

- Data controller: Irami (representative: Goenho Yang)
- Business registration number: 643-20-02370
- Privacy officer: Goenho Yang (representative), [support@kasa.page](mailto:support@kasa.page) — also the contact for access and other rights requests and privacy questions or complaints
- Effective date: December 14, 2026
