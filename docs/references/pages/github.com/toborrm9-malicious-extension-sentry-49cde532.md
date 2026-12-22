---
url: "https://github.com/toborrm9/malicious_extension_sentry"
title: "GitHub - toborrm9/malicious_extension_sentry: Malicious Extension Database"
site: "GitHub"
captured: "2026-12-22T08:01:05Z"
via: "live"
sha256: "cb44ad0031a051410106e5d6c0be4ae97047b79602a75f1082cd0cc9cfb3aacc"
wayback: "https://web.archive.org/web/20260819062642/https://github.com/toborrm9/malicious_extension_sentry"
cited_in:
  - "docs/research/open-source-projects.md"
---

# GitHub - toborrm9/malicious_extension_sentry: Malicious Extension Database

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://github.com/toborrm9/malicious_extension_sentry>
> Snapshot: <https://web.archive.org/web/20260819062642/https://github.com/toborrm9/malicious_extension_sentry>

https://www.buymeacoffee.com/toborrm9
https://github.com/toborrm9/malicious_extension_sentry/blob/main/Malicious-Extensions.md https://github.com/toborrm9/malicious_extension_sentry/blob/main/Malicious-Extensions.md https://chromewebstore.google.com/detail/malext-sentry/bpohikihiogjgmebpnbgnloipjaddibe

# Malicious Chrome/Edge Extensions Database

https://github.com/toborrm9/malicious_extension_sentry#malicious-chromeedge-extensions-database

An automatically updated database of Chrome extensions removed from the Chrome Web Store for containing malware, policy violation, or bundling unwanted software

## 🌐 Live Dashboard

https://github.com/toborrm9/malicious_extension_sentry#-live-dashboard

https://malext.io

Real-time search, filtering by threat category, and source reports, built on top of this database.

## 📖 Overview

https://github.com/toborrm9/malicious_extension_sentry#-overview

This repository maintains a current list of Chrome extensions that have been removed for malware, security violations, or malicious behavior. Since no regularly-updated public database exists for this purpose, this project automates the collection and aggregation of extension removals from multiple sources.

I created this project after searching for an updated list of malicious Chrome extensions and finding that most resources were outdated or incomplete. I'm committed to keeping this database alive and current through automated monitoring and community contributions.

## 🔍 MalExt Scanner

https://github.com/toborrm9/malicious_extension_sentry#-malext-scanner

⚡ Check YOUR extensions right now!

### Quick Start

https://github.com/toborrm9/malicious_extension_sentry#quick-start

Prefer a GUI? The [MalExt Sentry Chrome extension](https://chromewebstore.google.com/detail/malext-sentry/bpohikihiogjgmebpnbgnloipjaddibe) scans automatically every 6 hours in the background.

⚠️ Note: The extension scans per browser profile. If you use multiple profiles, install it in each one.

One-line install & scan:

Linux & macOS:

```
curl -O https://raw.githubusercontent.com/toborrm9/malicious_extension_sentry/main/malext.py && python3 malext.py
```

Windows PowerShell < v7:

```
Invoke-WebRequest -Uri https://raw.githubusercontent.com/toborrm9/malicious_extension_sentry/main/malext.py -OutFile malext.py; python3 malext.py
```

Windows PowerShell >= v7:

```
Invoke-WebRequest -Uri https://raw.githubusercontent.com/toborrm9/malicious_extension_sentry/main/malext.py -OutFile malext.py && python3 malext.py
```

### ✨ Features

https://github.com/toborrm9/malicious_extension_sentry#-features

- ✅ Cross-platform - Windows, macOS, Linux
- 🔍 Instant scan - Chrome, Edge, Chromium, Brave, Vivaldi, Opera + auto-discovered Chromium-based browsers
- 🌐 Auto-updates - Downloads latest database
- 🛡️ Zero install - Just Python 3
- 🔒 Privacy-first - 100% local scanning

### 📸 Example Output

https://github.com/toborrm9/malicious_extension_sentry#-example-output

Click to see example scan results

When safe:

```
╔════════════════════════════════════════════════════════════════════╗
║        ███╗   ███╗ █████╗ ██╗     ███████╗██╗  ██╗████████╗      ║
║        ████╗ ████║██╔══██╗██║     ██╔════╝╚██╗██╔╝╚══██╔══╝      ║
║        ██╔████╔██║███████║██║     █████╗   ╚███╔╝    ██║         ║
║        ██║╚██╔╝██║██╔══██║██║     ██╔══╝   ██╔██╗    ██║         ║
║        ██║ ╚═╝ ██║██║  ██║███████╗███████╗██╔╝ ██╗   ██║         ║
║        ╚═╝     ╚═╝╚═╝  ╚═╝╚══════╝╚══════╝╚═╝  ╚═╝   ╚═╝         ║
║              🛡️  Malicious Extension Scanner v1.0 🛡️              ║
║                    Created by: @toborrm9                          ║
╚════════════════════════════════════════════════════════════════════╝

💻 Detected OS: macOS
✅ Loaded 437 known malicious extension IDs
✅ Found 12 extensions (Chrome: 8, Edge: 4)

======================================================================
📊 SCAN RESULTS
======================================================================

✅ GOOD NEWS: No malicious extensions detected!
   All 12 extensions are clear.

```

When threats found:

```
⚠️  WARNING: 1 MALICIOUS EXTENSION(S) DETECTED!

🔴 REMOVE THESE IMMEDIATELY:
----------------------------------------------------------------------
❌ Malicious Extension
   ID: abcdefghijklmnopqrstuvwxyz123456
   Browser: Chrome (Default)

🛡️  HOW TO REMOVE:
   1. Open Chrome
   2. Go to chrome://extensions
   3. Find the extension and click 'Remove'

```

## 📰 Recent Security News

https://github.com/toborrm9/malicious_extension_sentry#-recent-security-news

- 2026-03-09: [Chrome Extension Turns Malicious After Ownership Transfer, Enabling Code Injection and Data Theft](https://thehackernews.com/2026/03/chrome-extension-turns-malicious-after.html)
- 2026-02-13: [Malicious Chrome Extensions Caught Stealing Business Data, Emails, and Browsing History](https://thehackernews.com/2026/02/malicious-chrome-extensions-caught.html)
- 2026-02-13: [Malicious Chrome Extension Steals Meta Business Manager Exports and TOTP 2FA Seeds](https://socket.dev/blog/malicious-chrome-extension-steals-meta-business-manager-exports-and-totp-2fa-seeds)
- 2026-02-12: [AiFrame”- Fake AI Assistant Extensions Targeting 260,000 Chrome Users via injected iframes](https://layerxsecurity.com/blog/aiframe-fake-ai-assistant-extensions-targeting-260000-chrome-users-via-injected-iframes/)
- 2026-01-28: [Malicious Chrome extensions can spy on your ChatGPT chats](https://www.malwarebytes.com/blog/news/2026/01/malicious-chrome-extensions-can-spy-on-your-chatgpt-chats)
- 2026-01-27: [Small Tools, Big Risk: When Browser Extensions Start Stealing API Keys](https://www.obsidiansecurity.com/blog/small-tools-big-risk-when-browser-extensions-start-stealing-api-keys)
- 2026-01-27: [Stanley — A $6,000 Russian Malware Toolkit with Chrome Web Store Guarantee](https://www.varonis.com/blog/stanley-malware-kit)
- 2026-01-27: [Malicious Chrome Extension Performs Hidden Affiliate Hijacking](https://socket.dev/blog/malicious-chrome-extension-performs-hidden-affiliate-hijacking)
- 2026-01-26: [How We Discovered A Campaign of 16 Malicious Extensions Built to Steal ChatGPT Accounts](https://layerxsecurity.com/blog/how-we-discovered-a-campaign-of-16-malicious-extensions-chatgpt/)
- 2026-01-26: [Chrome Extensions: Are you getting more than you bargained for?](https://www.security.com/threat-intelligence/chrome-extensions-are-you-getting-more-you-bargained)
- 2025-12-24: [Silent Takeover: How Purchased Chrome Extensions Became Remote-Controlled Webpage Manipulation Tools](https://layerxsecurity.com/blog/silent-takeover-how-purchased-chrome-extensions-became-remote-controlled-webpage-manipulation-tools/)
- 2025-12-15: [8 Million Users' AI Conversations Sold for Profit by "Privacy" Extensions](https://www.koi.ai/blog/urban-vpn-browser-extension-ai-conversations-data-collection)
- 2025-12-01: [4.3 Million Browsers Infected: Inside ShadyPanda's 7-Year Malware Campaign](https://www.koi.ai/blog/4-million-browsers-infected-inside-shadypanda-7-year-malware-campaign)

## 📊 Data Sources

https://github.com/toborrm9/malicious_extension_sentry#-data-sources

The database is automatically updated by aggregating information from:

- Chrome extension monitoring services
- Security research blogs and publications
- Threat intelligence feeds

## 🗃️ Database Structure

https://github.com/toborrm9/malicious_extension_sentry#️-database-structure

Each extension entry includes:

- Extension ID - Unique Chrome Web Store identifier
- Name - Extension name
- Date Added - When the extension was added to this database

## 🎯 Usage

https://github.com/toborrm9/malicious_extension_sentry#-usage

This database is intended for:

- Security research
- Extension vetting and analysis
- Building protective tools
- Threat intelligence

## 📁 Data Format

https://github.com/toborrm9/malicious_extension_sentry#-data-format

Data is available in multiple formats:

- .md - Markdown table
- .csv - Comma-separated values

## 🤝 Contributing

https://github.com/toborrm9/malicious_extension_sentry#-contributing

If you're aware of a malicious extension that should be included, please open an issue with:

- Extension ID
- Evidence or source of malicious behavior
- Date of discovery/removal

## ⚠️ Disclaimer

https://github.com/toborrm9/malicious_extension_sentry#️-disclaimer

This database is provided for research and educational purposes. The information is aggregated from public sources and automated monitoring. While efforts are made to ensure accuracy, false positives may occur. Always verify findings before taking action.

Made with ❤️ for browser security

⭐ Found this useful? Star the repo and share with others!
