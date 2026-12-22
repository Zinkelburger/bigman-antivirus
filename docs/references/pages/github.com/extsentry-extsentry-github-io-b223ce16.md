---
url: "https://github.com/extsentry/extsentry.github.io"
title: "GitHub - ExtSentry/ExtSentry.github.io: Browser Extension Threat Intelligence feed - extsentry.github.io"
site: "GitHub"
captured: "2026-12-22T08:00:38Z"
via: "live"
sha256: "4a15337bfbfa90dcefe36ec8c2ea8fd982425c3726a453254d2a3c2803efdd73"
wayback: "https://web.archive.org/web/20260421163957/https://github.com/ExtSentry/ExtSentry.github.io"
cited_in:
  - "docs/research/open-source-projects.md"
---

# GitHub - ExtSentry/ExtSentry.github.io: Browser Extension Threat Intelligence feed - extsentry.github.io

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://github.com/extsentry/extsentry.github.io>
> Snapshot: <https://web.archive.org/web/20260421163957/https://github.com/ExtSentry/ExtSentry.github.io>

# ExtSentry

https://github.com/extsentry/extsentry.github.io#extsentry

https://github.com/ExtSentry/ExtSentry.github.io/blob/main/logo.png

Threat intelligence feed for browser extensions

Track suspicious, malicious, and risky browser extensions in one place.

https://camo.githubusercontent.com/bb8f46245057af4f8b84d5c4b34efa6762402bd5f0352413a5c5abbac632c99c/68747470733a2f2f696d672e736869656c64732e696f2f62616467652f6d616e69666573742d76332d626c7565 https://camo.githubusercontent.com/50be2fa6e29033eec3d3496816c5c94caf98df26930ba3a42ba1de6fcf35fc4f/68747470733a2f2f696d672e736869656c64732e696f2f62616467652f76657273696f6e2d312e302e302d433236393446

[extsentry.github.io](https://extsentry.github.io)

Browser Extension Threat Intelligence

ExtSentry transforms the community-curated [browser extension threat list](https://github.com/mthcht/awesome-lists) into ready-to-import feeds for 16+ security platforms. Point your SIEM, SOAR, or threat intel platform at the output and start detecting malicious, suspicious, and unwanted browser extensions. Also include a remediation guide and forensic traces details for browser addons installations.

## Landing Page

https://github.com/extsentry/extsentry.github.io#landing-page

index.html is a standalone React single-page app that serves as the project's documentation and feed download hub.

## Threat Intelligence Feeds

https://github.com/extsentry/extsentry.github.io#threat-intelligence-feeds

| Feed File  | Platform / Format

| stix2_bundle.json  | STIX 2.1 Bundle - OpenCTI, TAXII, any CTI platform

| misp_event.json  | MISP Event (attributes + objects)

| misp_warninglist.json  | MISP Warning List

| sigma_rules_browser_extensions.yml  | Sigma Rules - process, file, registry + per-category

| yara_browser_extensions.yar  | YARA Rules - per-category + CRX hash matching

| suricata_browser_extensions.rules  | Suricata IDS Rules (HTTP URI matching)

| openioc_browser_extensions.ioc  | OpenIOC 1.1 (file path + registry)

| splunk_lookup_browser_extensions.csv  | Splunk Lookup Table

| elastic_detection_rule.ndjson  | Elastic Security Detection Rule (KQL)

| elastic_threat_intel.ndjson  | Elastic ECS-compliant Threat Intel docs

| sentinel_analytics_rule.kql  | Microsoft Sentinel KQL Analytics Rule

| sentinel_watchlist.csv  | Microsoft Sentinel Watchlist CSV

| opencti_import.csv  | OpenCTI CSV Connector import

| extsentry_ioc_feed.csv  | Enriched CSV (universal)

| extsentry_feed.json  | JSON Feed (universal)

| ioc_all_extension_ids.txt  | Plain text - all IDs, one per line

| ioc_malicious_extension_ids.txt  | Plain text - malicious only

| ioc_suspicious_extension_ids.txt  | Plain text - suspicious only

| ioc_crx_sha256_hashes.txt  | Plain text - CRX file SHA-256 hashes

## Extension Checker & Analyzers

https://github.com/extsentry/extsentry.github.io#extension-checker--analyzers

- The Extension Checker lets you look up extension IDs against the ExtSentry feeds. The Analyze Permissions tab accepts a manifest.json (or a .crx/.xpi upload) and produces a risk score with MITRE ATT&CK technique mapping for each permission.
- The Endpoint Inventory tab provides ready-to-run scripts (Python, PowerShell, Bash) that scan all user profiles on a system, enumerate every installed extension across Chrome, Edge, Brave, and Firefox, and cross-reference them against the live ExtSentry feed.

## Policy Generator

https://github.com/extsentry/extsentry.github.io#policy-generator

The Policy Generator creates browser extension blocklist/allowlist policies for Chrome (via ExtensionInstallBlocklist), Edge, and Firefox (ExtensionSettings). It can auto-populate the blocklist from the malicious feed and merge in custom IDs. The output is a ready-to-paste JSON policy or GPO-compatible configuration.

## Forensic Traces Guide

https://github.com/extsentry/extsentry.github.io#forensic-traces-guide

The Traces panel is a comprehensive forensic reference for investigating suspicious browser extensions across Windows, macOS, and Linux. It documents where browsers store extension data on disk (Preferences, Secure Preferences, extensions.json), relevant registry keys, process command-line patterns, and log sources to determine when and how an extension was installed and whether it was user-initiated or pushed via enterprise policy.

## Remediation Guide

https://github.com/extsentry/extsentry.github.io#remediation-guide

The Remediation panel walks through step-by-step incident response for these malicious browser extensions

## Contributing

https://github.com/extsentry/extsentry.github.io#contributing

Found a malicious or suspicious extension that isn't in the feed? Contributions are welcome! The upstream data lives in the mthcht/awesome-lists repository. To report an extension, open a pull request on the upstream CSV with the following fields: extension name, extension ID, wildcard pattern, category (malware, compromised, scam, PUP, PROXY/VPN, etc.), threat type (malicious, phishing, deceptive, offensive, greyware, sensitive, privacy, Defense Evasion), a reference link to a write-up or source, a description/comment, and the CRX SHA-256 hash if available. You can also use the "+ Contribute extension" button on the landing page, which pre-fills a GitHub issue template. To improve the tooling (feed generator, landing page, detection rules, inventory scripts), open an issue or PR directly on this repository.

## Automated Updates

https://github.com/extsentry/extsentry.github.io#automated-updates

Feeds are rebuilt hourly via GitHub Actions. See .github/workflows/generate_feeds.yml for the workflow.

## Data Source

https://github.com/extsentry/extsentry.github.io#data-source

All extension data is sourced from [mthcht/awesome-lists](https://github.com/mthcht/awesome-lists) - a community-maintained list of malicious, suspicious, and sensitive browser extensions. Contributions and corrections should be directed upstream.

## Related project

https://github.com/extsentry/extsentry.github.io#related-project

[ExtSentry-Guard](https://github.com/ExtSentry/ExtSentry-Guard) is a native browser extension that detects and block malicious extensions using the ExtSentry community threat feed

## License

https://github.com/extsentry/extsentry.github.io#license

MIT
