# GitHub automation

## Purpose

Own Caffeine-cli CI, security scanning, dependency update policy, and tagged cross-platform releases under `.github/workflows/`.

## Local Contracts

- Keep CI read-only, with explicit minimal token permissions and immutable action references.
- The tag release job alone may write release artifacts; all validation and security jobs are read-only.
- Do not restore the inherited A0 Lite/PyPI release workflow. Release notes must state actual CLI features and remaining parity/platform limits without calling a working CLI a prototype.
- Release assets are assembled and checksummed before publication: Linux x86_64 binary and `.deb`, Windows x86_64 `.exe`, plus macOS Intel and Apple Silicon binaries. Both macOS targets build on the current Intel runner image after older and Apple Silicon queues timed out. Never publish the machine-specific `caffeine-amortyx` wrapper.
- The release matrix only stages a draft after all target jobs pass. The macOS job runs on `macos-26-intel`, builds Intel natively, and cross-builds Apple Silicon; CI builds both targets on the same runner class. Install macOS Rust targets with the explicit `rustup` sequence used in CI. A manual dispatch may rebuild an existing exact version-and-commit tag after runner failure. Review every asset and checksum, enable immutable releases, then publish the draft. Document signing/notarization as unavailable until credentials and platform checks are configured.
- Tags are `v<crate-semver>.<full-commit-hash>` and the workflow verifies the tag matches the checked-out source.
- Run the workflow checks locally or through the managed Harness before changing required checks.
- Keep platform-specific contract jobs narrow when full parity suites depend on Unix process behavior; ensure Windows path mapping is exercised on a Windows runner.
- Keep CodeQL permissions limited to `security-events: write`, `actions: read`, and `contents: read`; pin the supported CodeQL Action major to an immutable commit and do not expose secrets to pull-request code.
- `SECURITY.md` owns private vulnerability reporting. Keep `docs/SECURITY_MODEL.md` aligned with actual repository settings and shipped runtime boundaries.
- CodeQL and dependency-review workflows must use least-privilege permissions and immutable action references. Do not use `pull_request_target` to run untrusted code.

## Work Guidance


## Verification

- `actionlint .github/workflows/*.yml` when `actionlint` is installed.
- Run the commands represented by changed jobs locally or through the managed Harness.

## Child DOX Index

None.
