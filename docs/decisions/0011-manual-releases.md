# 0011 Manual releases in dependency order

- Documented: December 13, 2026 (retrospective; see [record policy](README.md)).
- Status: accepted release policy; publication prerequisites remain separate.

**Context and problem**

Passing CI establishes a set of build/test results, while publishing also requires registry
eligibility, reviewed archives, matching macro versions and explicit platform qualification.

**Options considered**

1. Publish automatically from a matching version tag.
2. Review prerequisites and publish each distribution manually.

**Option chosen**

Option 2. No automatic tag, GitHub release or crates.io publication workflow. Publish the
matching internal macros package before graphics and verify the actual registry dependency.

**Reason**

The release operator reviews distribution evidence and blockers explicitly before making the
version available to users.

**Consequences accepted**

- Packaging, dry-runs, registry checks and release creation are separate manual steps.
- The repository version and green CI do not establish that canonical crate names are published.
- Stable API compatibility, native qualification and release notes require their own review.

**Evidence**

[Deployment policy and protocol](../deployment.md),
[CI workflow](../../.github/workflows/ci.yml) and
[macro dependency](../../crates/vmnl_graphics/Cargo.toml).
