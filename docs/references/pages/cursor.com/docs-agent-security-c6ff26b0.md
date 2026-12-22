---
url: "https://cursor.com/docs/agent/security"
title: "Agent security | SpaceXSI Docs"
site: "SpaceXSI Docs"
captured: "2026-12-22T20:21:33Z"
via: "live"
source_url: "https://docs.grok.com/build/agents-window/agent/security"
sha256: "e7b5fc96b958454d1f3832fbce65d46943f20c5435636a0cf978b60b2520f46c"
wayback: "https://web.archive.org/web/20261028025018/https://cursor.com/docs/agent/security"
cited_in:
  - "docs/research/hardening.md"
---

# Agent security | SpaceXSI Docs

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://cursor.com/docs/agent/security>
> Snapshot: <https://web.archive.org/web/20261028025018/https://cursor.com/docs/agent/security>

#### [Agent](https://docs.grok.com/build/agents-window/agent/security#agent)

Agent

# [Agent security](https://docs.grok.com/build/agents-window/agent/security#agent-security)

[View as Markdown](https://docs.grok.com/build/agents-window/agent/security.md)

AI can behave unexpectedly due to prompt injection, hallucinations, and other issues. Grok Build protects users with guardrails that limit what agents can do. By default, sensitive actions require your manual approval.

These controls and behaviors are Grok Build's defaults, and it recommends keeping them enabled.

## [First-party tool calls](https://docs.grok.com/build/agents-window/agent/security#first-party-tool-calls)

Grok Build includes tools that help agents write code: reading files, editing files, running terminal commands, searching the web, and more.

Reading files and searching code don't require approval. Use [.cursorignore](https://docs.grok.com/build/agents-window/reference/ignore-file) to block agent access to specific files. Actions that could expose sensitive data require your explicit approval.

Agents can modify workspace files without approval, except for configuration files. Changes save immediately to disk. Always use version control so you can revert changes. Configuration files (like workspace settings) need your approval first.

Warning: If you have auto-reload enabled, agent changes might execute before you can review them.

By default, terminal commands need your approval. To let trusted calls run without prompting, configure [Run Modes](https://docs.grok.com/build/agents-window/agent/security/run-modes). They range from a simple allowlist to the Auto-review classifier, and they're best-effort guardrails rather than a hard security boundary.

## [Third-party tool calls](https://docs.grok.com/build/agents-window/agent/security#third-party-tool-calls)

You can connect external tools using [MCP](https://docs.grok.com/build/agents-window/mcp). All MCP connections need your approval. After you approve an MCP connection, each tool call still needs individual approval before running. You can pre-approve specific tools with an [MCP allowlist](https://docs.grok.com/build/agents-window/reference/permissions#mcp-allowlist-format).

## [Network requests](https://docs.grok.com/build/agents-window/agent/security#network-requests)

Attackers could use network requests to steal data. Grok Build's tools only make network requests to:

- GitHub
- Direct link retrieval
- Web search providers

Agents cannot make arbitrary network requests with default settings.

## [Workspace trust](https://docs.grok.com/build/agents-window/agent/security#workspace-trust)

Grok Build supports [workspace trust](https://code.visualstudio.com/docs/editing/workspaces/workspace-trust), but it's disabled by default. When enabled, it prompts you to choose between normal or restricted mode for new workspaces. Restricted mode breaks AI features. For untrusted repos, use a basic text editor instead.

To enable workspace trust:

-

Open your user settings.json file

-

Add the following configuration:

JSON

```
"security.workspace.trust.enabled": true
```

Organizations can enforce this setting through MDM solutions.

## [Responsible disclosure](https://docs.grok.com/build/agents-window/agent/security#responsible-disclosure)

Found a vulnerability? Submit a report with details and steps to reproduce through our [public bug bounty program on HackerOne](https://hackerone.com/spacexsi).

See the program policy for scope and response timelines. For critical incidents, Grok Build notifies all users via email.
