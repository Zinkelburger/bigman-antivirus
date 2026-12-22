---
url: "https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html"
title: "Cursor AI Code Editor Flaw Enables Silent Code Execution via Malicious Repositories"
site: "The Hacker News"
captured: "2026-12-22T20:30:29Z"
via: "live"
sha256: "845593fab856523cf1b037f34684420fe37478b90358e9179c6c52cb207f4f39"
wayback: "https://web.archive.org/web/20260817020219/https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html"
cited_in:
  - "docs/research/hardening.md"
---

# Cursor AI Code Editor Flaw Enables Silent Code Execution via Malicious Repositories

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html>
> Snapshot: <https://web.archive.org/web/20260817020219/https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html>

# [Cursor AI Code Editor Flaw Enables Silent Code Execution via Malicious Repositories](https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html)

Ravie LakshmananSep 12, 2025AI Security / Vulnerability

https://blogger.googleusercontent.com/img/b/R29vZ2xl/AVvXsEjHAKp4IJAmSiZWoK0v8XwpRWrn3YLZ3PZpvLMobinGLjEO70UTmZ36b5CVT00TuJSGsFuBPHO26VzxBZQ3OCgnLB09bj9R0OPIuyO3dm9sTyhvqdttKb1MH2xW6LVamsUJmZweRAreHKA5ddL9T3PMgRwwS6p45PailemmFl61xIGqWOTBmkeangb6d42Q/s1700-nu-rw-lo-l85-e365/editor.jpg

A security weakness has been disclosed in the artificial intelligence (AI)-powered code editor [Cursor](https://thehackernews.com/2025/08/cursor-ai-code-editor-vulnerability.html) that could trigger code execution when a maliciously crafted repository is opened using the program.

The issue stems from the fact that an out-of-the-box security setting is disabled by default, opening the door for attackers to run arbitrary code on users' computers with their privileges.

"Cursor ships with Workspace Trust disabled by default, so VS Code-style tasks configured with runOptions.runOn: 'folderOpen' auto-execute the moment a developer browses a project," Oasis Security [said](https://www.oasis.security/blog/cursor-security-flaw) in an analysis. "A malicious .vscode/tasks.json turns a casual 'open folder' into silent code execution in the user's context."

Cursor is an AI-powered fork of Visual Studio Code, which supports a feature called [Workspace Trust](https://code.visualstudio.com/docs/editing/workspaces/workspace-trust) to allow developers to safely browse and edit code regardless of where it came from or who wrote it.

With this option disabled, an attacker can make available a project in GitHub (or any platform) and include a hidden "autorun" instruction that instructs the IDE to execute a task as soon as a folder is opened, causing malicious code to be executed when the victim attempts to browse the booby-trapped repository in Cursor.

"This has the potential to leak sensitive credentials, modify files, or serve as a vector for broader system compromise, placing Cursor users at significant risk from supply chain attacks," Oasis Security researcher Erez Schwartz said.

To counter this threat, users are advised to enable Workplace Trust in Cursor, open untrusted repositories in a different code editor, and audit them before opening them in the tool.

https://thehackernews.uk/network-defense-dd

The development comes as [prompt injections and jailbreaks](https://thehackernews.com/2025/08/cursor-ai-code-editor-fixed-flaw.html) have [emerged](https://thehackernews.com/2025/08/someone-created-first-ai-powered.html) as a stealthy and systemic threat plaguing AI-powered coding and reasoning agents like Claude Code, [Cline](https://embracethered.com/blog/posts/2025/cline-vulnerable-to-data-exfiltration/), [K2 Think](https://adversa.ai/ai-reasoning-leakage-vulnerability-uae-mbzuai-g42-k2-think-jailbreak/), and [Windsurf](https://embracethered.com/blog/posts/2025/windsurf-dangers-lack-of-security-controls-for-mcp-server-tool-invocation/), allowing threat actors to [embed](https://arxiv.org/abs/2411.01077) malicious instructions in [sneaky ways](https://repello.ai/blog/prompt-injection-using-emojis) to trick the systems into performing malicious actions or leaking data from software development environments.

Software supply chain security outfit Checkmarx, in a report last week, revealed how Anthropic's newly introduced [automated security reviews](https://www.anthropic.com/news/automate-security-reviews-with-claude-code) in Claude Code could inadvertently expose projects to security risks, including instructing it to ignore vulnerable code through prompt injections, causing developers to push malicious or insecure code past security reviews.

"In this case, a carefully written comment can convince Claude that even plainly dangerous code is completely safe," the company [said](https://checkmarx.com/zero-post/bypassing-claude-code-how-easy-is-it-to-trick-an-ai-security-reviewer/). "The end result: a developer – whether malicious or just trying to shut Claude up – can easily trick Claude into thinking a vulnerability is safe."

Another problem is that the AI inspection process also generates and executes test cases, which could lead to a scenario where malicious code is run against production databases if Claude Code isn't properly sandboxed.

https://blogger.googleusercontent.com/img/b/R29vZ2xl/AVvXsEjNzBhDry7fgrngBCk_6q_dbKgaI2RCQpyEsEnfNWbSQz5bPaXTgu5M7vUj2mbdCZ727V0cX5CRDAt1cnAhvwI3Rtjvp950Gj6TeKJCjoTYJEJmna5Lly1GZ4qAXyNrWDYPy3D0-_YCUJpEEvgiJqw8wWRNSEZtPsYtKpcCP27UC0jM7kPAgF0e4I1ZAky8/s1700-nu-rw-lo-l85-e365/claude.jpg

The AI company, which also recently [launched](https://www.anthropic.com/news/create-files) a new file creation and editing feature in Claude, has warned that the feature carries prompt injection risks due to it running in a "sandboxed computing environment with limited internet access."

Specifically, it's possible for a bad actor to "inconspicuously" add instructions via external files or websites – aka indirect prompt injection – that trick the chatbot into downloading and running untrusted code or reading sensitive data from a knowledge source connected via the Model Context Protocol ([MCP](https://thehackernews.com/2025/07/critical-vulnerability-in-anthropics.html)).

"This means Claude can be tricked into sending information from its context (e.g., prompts, projects, data via MCP, Google integrations) to malicious third parties," Anthropic [said](https://support.anthropic.com/en/articles/12111783-create-and-edit-files-with-claude). "To mitigate these risks, we recommend you monitor Claude while using the feature and stop it if you see it using or accessing data unexpectedly."

That's not all. Late last month, the company also revealed browser-using AI models like Claude for Chrome can face prompt injection attacks, and that it has implemented several defenses to address the threat and reduce the attack success rate of 23.6% to 11.2%.

"New forms of prompt injection attacks are also constantly being developed by malicious actors," it [added](https://www.anthropic.com/news/claude-for-chrome). "By uncovering real-world examples of unsafe behavior and new attack patterns that aren’t present in controlled tests, we’ll teach our models to recognize the attacks and account for the related behaviors, and ensure that safety classifiers will pick up anything that the model itself misses."

https://thehackernews.uk/data-breach-aid-gif3

At the same time, these tools have also been found susceptible to traditional security vulnerabilities, broadening the attack surface with potential real-world impact -

- A WebSocket authentication bypass in [Claude Code IDE extensions](https://securitylabs.datadoghq.com/articles/claude-mcp-cve-2025-52882/) ([CVE-2025-52882](https://github.com/anthropics/claude-code/security/advisories/GHSA-9f65-56v6-gxw7), CVSS score: 8.8) that could have allowed an attacker to connect to a victim's unauthenticated local WebSocket server simply by luring them to visit a website under their control, enabling remote command execution
- An SQL injection vulnerability in the [Postgres MCP server](https://securitylabs.datadoghq.com/articles/mcp-vulnerability-case-study-SQL-injection-in-the-postgresql-mcp-server/) that could have allowed an attacker to bypass the read-only restriction and execute arbitrary SQL statements
- A path traversal vulnerability in [Microsoft NLWeb](https://medium.com/@guanaonan/three-dots-to-root-how-i-found-a-path-traversal-in-microsofts-agentic-web-nlweb-4e8d8f483327) that could have allowed a remote attacker to read sensitive files, including system configurations ("/etc/passwd") and cloud credentials (.env files), using a specially crafted URL
- An incorrect authorization vulnerability in [Lovable](https://thehackernews.com/2025/06/weekly-recap-apt-intrusions-ai-malware.html#:~:text=Security%20Flaw%20in%20Lovable%20Allows%20Access%20to%20Sensitive%20Data) (CVE-2025-48757, CVSS score: 9.3) that could have allowed remote unauthenticated attackers to read or write to arbitrary database tables of generated sites
- Open redirect, stored cross-site scripting (XSS), and sensitive data leakage vulnerabilities in [Base44](https://www.imperva.com/blog/critical-flaws-in-base44-exposed-sensitive-data-and-allowed-account-takeovers/) that could have allowed attackers to access the victim's apps and development workspace, harvest API keys, inject malicious logic into user-generated applications, and exfiltrate data
- A vulnerability in [Ollama Desktop](https://gitlab-com.gitlab.io/gl-security/security-tech-notes/red-team-tech-notes/ollama-driveby/#drive-by-attack-in-ollama-desktop-v0100) arising as a result of incomplete cross-origin controls that could have allowed an attacker to stage a drive-by attack, where visiting a malicious website can reconfigure the application's settings to intercept chats and even alter responses using poisoned models

"As AI-driven development accelerates, the most pressing threats are often not exotic AI attacks but failures in classical security controls," Imperva said. "To protect the growing ecosystem of 'vibe coding' platforms, security must be treated as a foundation, not an afterthought."

Found this article interesting? Follow us on [Google News](https://news.google.com/publications/CAAqLQgKIidDQklTRndnTWFoTUtFWFJvWldoaFkydGxjbTVsZDNNdVkyOXRLQUFQAQ), [Twitter](https://twitter.com/thehackersnews) and [LinkedIn](https://www.linkedin.com/company/thehackernews/) to read more exclusive content we post.

SHARE [](https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html#link_share) [](https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html#link_share) [](https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html#link_share) 

[Tweet](https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html#link_share)

[Share](https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html#link_share)

[Share](https://thehackernews.com/2025/09/cursor-ai-code-editor-flaw-enables.html#link_share)

Share

SHARE 

[AI Security](https://thehackernews.com/search/label/AI%20Security), [Application Security](https://thehackernews.com/search/label/Application%20Security), [Code Editors](https://thehackernews.com/search/label/Code%20Editors), [cybersecurity](https://thehackernews.com/search/label/cybersecurity), [data breach](https://thehackernews.com/search/label/data%20breach), [Prompt Injection](https://thehackernews.com/search/label/Prompt%20Injection), [Secure Development](https://thehackernews.com/search/label/Secure%20Development), [software security](https://thehackernews.com/search/label/software%20security), [supply chain attack](https://thehackernews.com/search/label/supply%20chain%20attack), [Vulnerability](https://thehackernews.com/search/label/Vulnerability)

⚡ Top Stories This Week

[Google Finds New Way to Trigger Critical Linux Kernel Flaw Without Multipath TCP](https://thehackernews.com/2026/12/google-finds-new-way-to-trigger.html)

[Hackers Exploit Two Acronis Backup Plugin Flaws Threatening Linux Hosting Servers](https://thehackernews.com/2026/12/hackers-exploit-two-acronis-backup.html)

[Hackers Exploit Eight Mitel MiCollab and MiVoice Flaws, Including Critical RCE Bugs](https://thehackernews.com/2026/12/hackers-exploit-eight-mitel-micollab.html)

[Critical LiteLLM Proxy Flaws Enable Admin Takeover and AI Provider API Key Theft](https://thehackernews.com/2026/12/critical-litellm-proxy-flaws-enable.html)

[Apache Traffic Server Patches 39 Vulnerabilities, Including Two CVSS 3.1 Flaws Scoring 10.0](https://thehackernews.com/2026/12/apache-traffic-server-patches-39.html)

[1Password Hack Began With a Fake Job Interview and Led to Customer Account Data Theft](https://thehackernews.com/2026/12/1password-hack-began-with-fake-job.html)

[Critical ServiceNow AI Platform Bug Exploited in Attacks Allows Unauthenticated Code Execution](https://thehackernews.com/2026/12/critical-servicenow-ai-platform-bug.html)

[Critical VMware Flaws Could Enable VM Escape and Arbitrary Code Execution on Hosts](https://thehackernews.com/2026/12/four-critical-vmware-flaws-could-enable.html)

[Critical Node.js 26 JSON.parse Flaw Could Allow Unauthenticated Remote Code Execution](https://thehackernews.com/2026/12/critical-nodejs-26-jsonparse-flaw-could.html)

[ThreatsDay: 18-Second Account Hijack, AI-Powered Bank Hacks, 100+ Critical Flaws and 17 More Stories](https://thehackernews.com/2026/12/threatsday-18-second-account-hijack-ai.html)

[PHP Patches 5 Critical Flaws, Including Decades-Old Command Execution Bugs in Its Apache Module](https://thehackernews.com/2026/12/php-patches-four-potential-rce-flaws.html)

[Candiru-Linked WeChat Exploit Enabled Zero-Click Code Execution on Android via Friend Requests](https://thehackernews.com/2026/12/candiru-linked-wechat-exploit-enabled.html)

[Suspected Hack-for-Hire Group Targets Gulf Strategic Sectors With Targeted Credential Phishing](https://thehackernews.com/2026/12/suspected-hack-for-hire-group-targets.html)

[Hackers Breach U.S. Justice Department Emergency Alert System Using AI-Assisted Attack Tools](https://thehackernews.com/2026/12/hackers-breach-us-justice-department.html)

[Hackers Exploit Critical FortiWeb Flaw to Plant Admin Backdoors that Survive Patching](https://thehackernews.com/2026/12/hackers-exploit-critical-fortiweb-flaw.html)

[New Linux 'Dirty Wrap' Exploit Lets Unprivileged Users Gain Root Across Major Distributions](https://thehackernews.com/2026/12/new-linux-dirty-wrap-exploit-lets.html)

[Cisco Discloses Actively Exploited CVSS 10.0 VPN RCE Flaw in ASA and FTD Firewalls](https://thehackernews.com/2026/12/cisco-discloses-actively-exploited-cvss.html)

[Germany Sends Security Alerts to Keenadu-Infected Android Devices Using the Backdoor Itself](https://thehackernews.com/2026/12/germany-sends-security-alerts-to.html)

[Two Redis Engineers' GitHub Accounts Hijacked in Attack Targeting Linux Package-Signing Key](https://thehackernews.com/2026/12/two-redis-engineers-github-accounts.html)

[GitLab Patches Critical ExifTool Flaw That Could Enable Code Execution via Crafted Images](https://thehackernews.com/2026/12/gitlab-patches-critical-exiftool-flaw.html)

[24-Year-Old Oracle24Shell Database Flaw Lets Attackers Run Server Commands Without a Login](https://thehackernews.com/2026/12/24-year-old-oracle24shell-database-flaw.html)

[Flawed Signatures Let Researchers Recover 678 Bitcoin Taproot Private Keys That Held 103 BTC](https://thehackernews.com/2026/12/flawed-signatures-let-researchers.html)

[Self-Spreading Worm Exploits Critical ASP.NET RCE Flaw to Infect Microsoft IIS Servers](https://thehackernews.com/2026/12/self-spreading-worm-exploits-critical.html)

[Rebuild the planet](https://thehackernews.com/2026/12/rebuild-planet.html)

[When Attackers Move at Machine Speed: 7 Predictions for Cybersecurity in 2027](https://thehackernews.com/2026/12/when-attackers-move-at-machine-speed-7.html)

⭐ Featured Resources

[Register for 40 Hands-On Cybersecurity Courses at SANS Cyber Defense Initiative 2026](https://thehackernews.uk/sans-cdi-2026)

[Scale SOC Investigations With ANY.RUN’s Interactive Sandbox and Threat Intelligence](https://thehackernews.uk/threat-report-2026)

[Download the CISO's Guide to Mitigating Exposure Risk Before Permanent Remediation](https://thehackernews.uk/ciso-exposure-close)

[[Webinar] Learn How AI-Driven Attacks Are Shrinking SOC Detection and Response Windows](https://thehackernews.uk/december-soc-research)
