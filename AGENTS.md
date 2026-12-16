# SFM validation

- Map the changed behavior and affected failure paths to named tests. Add a focused regression when coverage is missing. Run relevant tests yourself and use isolated fixtures.
- Default to targeted Rust filters and Playwright cases. On headless Linux, prefix renderer commands with `xvfb-run -a` when needed. Use broader suites for release validation, broad changes or an explicit request.
- Check the selected tests, exit status and skips. A zero-match run, missing fixture, early return or mock cannot establish native acceptance.
- When updating release validation docs, mark each verified scenario complete with the command, platform and evidence. Keep unexecuted platform cases explicit and link their automated job or fixture. Keep prior results distinct from current runs.
- Automate repeatable checks instead of assigning manual verification to the user. Report specific blockers when the required environment is unavailable.
