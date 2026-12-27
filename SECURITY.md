# Security Policy

TorkEngine is an open-source game engine developed by **AeonCoreX**.
We take the security of the engine, its editor tooling, and the games
built with it seriously, and we appreciate responsible disclosure from
the community.

## Supported versions

TorkEngine has not published a stable release yet. Until the first
stable release, security fixes are made on the `main` branch only.

| Version | Supported |
|---|---|
| `main` (0.1.0-dev, pre-release) | ✅ |
| Any earlier snapshot or fork | ❌ |

Once stable releases begin, this table will list the release lines
that receive security fixes. Only the latest stable release line is
guaranteed to receive them; older lines may be supported on a
best-effort basis.

## Reporting a vulnerability

Please disclose security vulnerabilities responsibly — do **not** open
a public issue, discussion, or pull request for them, and do not
publish details before a fix is available.

Report privately through either channel:

- **GitHub private vulnerability reporting:**
  https://github.com/AeonCoreX-Lab/TorkEngine/security/advisories/new
- **Email:** aeoncorexbd@gmail.com

Please include as much of the following as you can:

- A clear description of the vulnerability and its impact
- The affected component (engine core, module/Gem, editor plugin,
  build or release tooling) and version or commit
- The platform and configuration where you observed it
- Steps to reproduce, ideally with a minimal example project or input
- Any suggested fix or mitigation, if you have one

If you are unsure whether something is a security issue, report it
privately anyway and we will help classify it.

## What to expect

- **Acknowledgement:** we aim to acknowledge your report within
  **3 business days**.
- **Triage:** we aim to confirm or refute the issue and assess its
  severity within **7 days** of acknowledgement, and we will keep you
  informed while we investigate.
- **Fix:** confirmed vulnerabilities are fixed on `main` as a
  priority, with critical issues handled first. Where a stable release
  line is supported, the fix is backported to it.
- **Disclosure:** we follow coordinated disclosure. Details are
  published together with the fix, normally within **90 days** of the
  original report, or sooner by mutual agreement. If a fix needs more
  time, we will discuss an extension with you rather than let the
  deadline pass silently.
- **Credit:** with your permission, we are happy to credit you in the
  release notes and security advisory.

There is currently no paid bug-bounty programme. Reports are handled
on a good-faith basis, and we are grateful for them.

## Scope

In scope:

- Engine core, modules/Gems, and the editor plugin in this repository
- Build, export, and release tooling shipped from this repository
- Default configurations and templates we publish

Out of scope:

- Vulnerabilities in third-party components that are also present
  upstream (for example Godot or other integrated libraries) — please
  report those to the upstream project as well; if TorkEngine's
  integration makes the issue worse or exposes it by default, that part
  is in scope here
- Games and applications built with TorkEngine by third parties
- Social engineering, physical attacks, and volumetric
  denial-of-service against infrastructure we do not operate
- Issues that require an already-compromised machine or account

## Safe harbour

We will not pursue legal action against researchers who, in good
faith, discover and privately report vulnerabilities in accordance
with this policy, avoid privacy violations and service disruption,
and do not access or modify data beyond what is necessary to
demonstrate the issue.

## Security advisories

Published advisories and fixes are recorded in the repository's
[GitHub Security Advisories](https://github.com/AeonCoreX-Lab/TorkEngine/security/advisories)
and noted in [CHANGELOG.md](CHANGELOG.md).
