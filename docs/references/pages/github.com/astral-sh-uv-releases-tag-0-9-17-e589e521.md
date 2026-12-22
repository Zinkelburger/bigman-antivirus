---
url: "https://github.com/astral-sh/uv/releases/tag/0.9.17"
title: "Release 0.9.17 · astral-sh/uv"
site: "GitHub"
captured: "2026-12-22T20:21:34Z"
via: "live"
sha256: "5db3c57186c4322511f6e4d874c3466a5a1ba1157918138162e6e60be5e21617"
wayback: "https://web.archive.org/web/20261103160755/https://github.com/astral-sh/uv/releases/tag/0.9.17"
cited_in:
  - "docs/research/hardening.md"
---

# Release 0.9.17 · astral-sh/uv

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://github.com/astral-sh/uv/releases/tag/0.9.17>
> Snapshot: <https://web.archive.org/web/20261103160755/https://github.com/astral-sh/uv/releases/tag/0.9.17>

## Repository navigation

# 0.9.17

[github-actions](https://github.com/apps/github-actions) released this  09 Dec 23:05

Immutable release. Only release title and notes can be modified.

[0.9.17](https://github.com/astral-sh/uv/tree/0.9.17)

[2b5d65e](https://github.com/astral-sh/uv/commit/2b5d65e61d829bc81ce116388f849174d56a84ca)

This commit was created on GitHub.com and signed with GitHub’s verified signature.

GPG key ID: B5690EEEBB952194

Verified

[Learn about vigilant mode](https://docs.github.com/github/authenticating-to-github/displaying-verification-statuses-for-all-of-your-commits).

## Release Notes

Released on 2025-12-09.

### Enhancements

- Add torch-tensorrt and torchao to the PyTorch list ([#17053](https://github.com/astral-sh/uv/pull/17053))
- Add hint for misplaced --verbose in uv tool run ([#17020](https://github.com/astral-sh/uv/pull/17020))
- Add support for relative durations in exclude-newer (a.k.a., dependency cooldowns) ([#16814](https://github.com/astral-sh/uv/pull/16814))
- Add support for relocatable nushell activation script ([#17036](https://github.com/astral-sh/uv/pull/17036))

### Bug fixes

- Respect dropped (but explicit) indexes in dependency groups ([#17012](https://github.com/astral-sh/uv/pull/17012))

### Documentation

- Improve source-exclude reference docs ([#16832](https://github.com/astral-sh/uv/pull/16832))
- Recommend UV_NO_DEV in Docker installs ([#17030](https://github.com/astral-sh/uv/pull/17030))
- Update UV_VERSION in docs for GitLab CI/CD ([#17040](https://github.com/astral-sh/uv/pull/17040))

## Install uv 0.9.17

### Install prebuilt binaries via shell script

```
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/astral-sh/uv/releases/download/0.9.17/uv-installer.sh | sh
```

### Install prebuilt binaries via powershell script

```
powershell -ExecutionPolicy Bypass -c "irm https://github.com/astral-sh/uv/releases/download/0.9.17/uv-installer.ps1 | iex"
```

## Download uv 0.9.17

| File  | Platform  | Checksum

| [uv-aarch64-apple-darwin.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-apple-darwin.tar.gz)  | Apple Silicon macOS  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-apple-darwin.tar.gz.sha256)

| [uv-x86_64-apple-darwin.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-apple-darwin.tar.gz)  | Intel macOS  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-apple-darwin.tar.gz.sha256)

| [uv-aarch64-pc-windows-msvc.zip](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-pc-windows-msvc.zip)  | ARM64 Windows  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-pc-windows-msvc.zip.sha256)

| [uv-i686-pc-windows-msvc.zip](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-i686-pc-windows-msvc.zip)  | x86 Windows  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-i686-pc-windows-msvc.zip.sha256)

| [uv-x86_64-pc-windows-msvc.zip](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-pc-windows-msvc.zip)  | x64 Windows  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-pc-windows-msvc.zip.sha256)

| [uv-aarch64-unknown-linux-gnu.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-unknown-linux-gnu.tar.gz)  | ARM64 Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-unknown-linux-gnu.tar.gz.sha256)

| [uv-i686-unknown-linux-gnu.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-i686-unknown-linux-gnu.tar.gz)  | x86 Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-i686-unknown-linux-gnu.tar.gz.sha256)

| [uv-powerpc64-unknown-linux-gnu.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-powerpc64-unknown-linux-gnu.tar.gz)  | PPC64 Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-powerpc64-unknown-linux-gnu.tar.gz.sha256)

| [uv-powerpc64le-unknown-linux-gnu.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-powerpc64le-unknown-linux-gnu.tar.gz)  | PPC64LE Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-powerpc64le-unknown-linux-gnu.tar.gz.sha256)

| [uv-riscv64gc-unknown-linux-gnu.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-riscv64gc-unknown-linux-gnu.tar.gz)  | RISCV Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-riscv64gc-unknown-linux-gnu.tar.gz.sha256)

| [uv-s390x-unknown-linux-gnu.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-s390x-unknown-linux-gnu.tar.gz)  | S390x Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-s390x-unknown-linux-gnu.tar.gz.sha256)

| [uv-x86_64-unknown-linux-gnu.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-unknown-linux-gnu.tar.gz)  | x64 Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-unknown-linux-gnu.tar.gz.sha256)

| [uv-armv7-unknown-linux-gnueabihf.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-armv7-unknown-linux-gnueabihf.tar.gz)  | ARMv7 Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-armv7-unknown-linux-gnueabihf.tar.gz.sha256)

| [uv-aarch64-unknown-linux-musl.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-unknown-linux-musl.tar.gz)  | ARM64 MUSL Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-aarch64-unknown-linux-musl.tar.gz.sha256)

| [uv-i686-unknown-linux-musl.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-i686-unknown-linux-musl.tar.gz)  | x86 MUSL Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-i686-unknown-linux-musl.tar.gz.sha256)

| [uv-x86_64-unknown-linux-musl.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-unknown-linux-musl.tar.gz)  | x64 MUSL Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-x86_64-unknown-linux-musl.tar.gz.sha256)

| [uv-arm-unknown-linux-musleabihf.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-arm-unknown-linux-musleabihf.tar.gz)  | ARMv6 MUSL Linux (Hardfloat)  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-arm-unknown-linux-musleabihf.tar.gz.sha256)

| [uv-armv7-unknown-linux-musleabihf.tar.gz](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-armv7-unknown-linux-musleabihf.tar.gz)  | ARMv7 MUSL Linux  | [checksum](https://github.com/astral-sh/uv/releases/download/0.9.17/uv-armv7-unknown-linux-musleabihf.tar.gz.sha256)

## Verifying GitHub Artifact Attestations

The artifacts in this release have attestations generated with GitHub Artifact Attestations. These can be verified by using the [GitHub CLI](https://cli.github.com/manual/gh_attestation_verify):

```
gh attestation verify <file-path of downloaded artifact> --repo astral-sh/uv
```

You can also download the attestation from [GitHub](https://github.com/astral-sh/uv/attestations) and verify against that directly:

```
gh attestation verify <file-path of downloaded artifact> --bundle <file-path of downloaded attestation>
```

Assets 45

Loading

50 people reacted
