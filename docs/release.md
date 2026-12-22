# SFM release guide

## Maintain the changelog

Record user-visible changes under Unreleased in the [changelog](../CHANGELOG.md).
Group entries under Added, Changed, Fixed or Removed, omitting empty sections.

## Prepare a tag

Before tagging, move the Unreleased entries under a new version heading with
the planned publication date in YYYY-MM-DD format. Leave an empty Unreleased
heading above it. Update the links at the bottom so the new version compares
the previous published tag with the new tag and Unreleased compares the new
tag with `main`. Include these changes in the commit you tag.

Verify that the versions in the npm and Cargo manifests, both lockfiles and
the Tauri configuration agree. Tag the reviewed commit using `sfm-0.1.4` or
`v0.1.4` as the naming pattern. The tag must exist on GitHub and contain
the [release workflow](../.github/workflows/release.yml) and the scripts
required for [Windows validation](windows-release.md).

## Run GitHub Actions

In GitHub Actions, select **Draft desktop release**, choose **Run workflow**
and enter the existing tag. The build checks out the tagged source.

- Set `create_draft` to false to validate the packages and upload workflow artifacts.
- Leave `create_draft` enabled to also create a draft prerelease with generated notes.

Both modes check version consistency. Ubuntu runs the renderer checks and
builds DEB, RPM and AppImage packages. Windows builds MSI and NSIS installers
and validates both installations, SMB access, cross-volume moves and Explorer
drag-and-drop on the disposable runner.

## Review the draft

Draft creation requires both jobs to succeed and exactly one nonempty installer
of each expected format. Check the five attachments, version and generated
notes before publishing. Copy the new changelog section into the draft
description and check that the date matches publication day. The workflow
leaves publication to the maintainer.
