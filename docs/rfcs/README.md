# TorkEngine design proposals (RFCs)

An RFC is a short design document for a change too large or too
consequential to review as a bare pull request: a new backend, a new
default, a breaking API change, a change to the patch layer or module
system. Its job is to reach agreement on the design before anyone
spends weeks implementing something that will not be merged, and to
leave a record of why the engine works the way it does.

RFCs are not feature requests. If you want a capability but have no
design yet, open a feature proposal issue or a discussion instead.
Small fixes and obvious improvements do not need an RFC.

## Process

1. Copy [`template.md`](template.md) to `docs/rfcs/0000-short-name.md`
   and fill it in.
2. Open a pull request adding that file. The PR discussion is the RFC
   discussion.
3. Maintainers accept, request changes, or decline with reasons. On
   acceptance the file is renamed with its PR number
   (`docs/rfcs/0123-short-name.md`) and merged; implementation can then
   proceed in normal PRs that link back to it.
4. An accepted RFC is a design agreement, not a promise of a release
   date. If implementation reveals the design is wrong, update the RFC
   in a follow-up PR rather than silently diverging.
