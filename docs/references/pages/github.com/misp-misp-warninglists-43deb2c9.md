---
url: "https://github.com/MISP/misp-warninglists"
title: "GitHub - MISP/misp-warninglists: Warning lists to inform users of MISP about potential false-positives or other information in indicators"
site: "GitHub"
captured: "2026-12-22T07:59:25Z"
via: "live"
sha256: "e117fc0b304a640c538c8abd0066dfdca396b994124db04dd8b0401308e1fc68"
wayback: "https://web.archive.org/web/20260924135830/https://github.com/MISP/misp-warninglists"
cited_in:
  - "docs/research/open-source-projects.md"
---

# GitHub - MISP/misp-warninglists: Warning lists to inform users of MISP about potential false-positives or other information in indicators

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://github.com/MISP/misp-warninglists>
> Snapshot: <https://web.archive.org/web/20260924135830/https://github.com/MISP/misp-warninglists>

# misp-warninglist

https://github.com/MISP/misp-warninglists#misp-warninglist

https://raw.githubusercontent.com/MISP/misp-warninglists/refs/heads/main/doc/misp-warning.png

misp-warninglists are lists of well-known indicators that can be associated to potential false positives, errors or mistakes.

https://github.com/MISP/misp-warninglists/workflows/Python%20application/badge.svg

Warning lists are integrated into MISP to display an informational or warning box at both the event and attribute levels whenever matching indicators are found in one of the lists.

These lists are also used at the API level to help filter potential false positives. In MISP, warning lists can be enabled or disabled globally, depending on an organization's practices. They are also reused by many other open-source projects.

There is also a standalone software project called [misp-feedback](https://github.com/MISP/misp-feedback), which is designed to use warning lists, expose an API for other services, and provide a command-line interface.

# lists

https://github.com/MISP/misp-warninglists#lists

- [akamai/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/akamai/list.json) - List of known Akamai IP ranges - Akamai IP ranges from BGP search
- [alexa/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/alexa/list.json) - Top 1000 website from Alexa - Event contains one or more entries from the top 1000 of the most used website (Alexa).
- [alphastrike-research-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/alphastrike-research-nt-scanning/list.json) - Alphastrike research IP Ranges Used for Scanning - List containing IP's associated with the Alphastrike research scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [alphastrike-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/alphastrike-scanning/list.json) - Alpha Strike Labs IP Ranges Used for Scanning - List containing IP ranges associated with Alpha Strike Labs scanning infrastructure. Alpha Strike Labs GmbH (AS208843) operates legitimate security research and internet-wide scanning services [https://ipinfo.io/AS208843]
- [amazon-aws/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/amazon-aws/list.json) - List of known Amazon AWS IP address ranges - Amazon AWS IP address ranges (https://ip-ranges.amazonaws.com/ip-ranges.json)
- [apple-domains/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/apple-domains/list.json) - List of known Apple hosts for enterprise networks - Hosts that Apple products need to access on enterprise networks, merged from Apple's support article (https://support.apple.com/en-us/101555) and the v2fly domain-list-community 'apple' data set (and its includes).
- [apple-ipv4/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/apple-ipv4/list.json) - List of known Apple IPv4 ranges - Apple IPv4 ranges announced by AS714 and AS6185
- [apple-ipv6/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/apple-ipv6/list.json) - List of known Apple IPv6 ranges - Apple IPv6 ranges announced by AS714 and AS6185
- [apple/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/apple/list.json) - List of known Apple IP ranges - IP ranges assigned to Apple
- [automated-malware-analysis/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/automated-malware-analysis/list.json) - List of known domains used by automated malware analysis services & security vendors - Domains used by automated malware analysis services & security vendors
- [bank-website/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/bank-website/list.json) - List of known bank domains - Event contains one or more entries of known banking website
- [bufferover-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/bufferover-nt-scanning/list.json) - Bufferover IP Ranges Used for Scanning - List containing IP's associated with the Bufferover scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [bunny-net/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/bunny-net/list.json) - List of known Bunny.net CDN ranges - List of known Bunny.net CDN IP ranges (https://support.bunny.net/hc/en-us/articles/115003578911-How-to-detect-when-BunnyCDN-PoP-servers-are-accessing-your-backend)
- [cachefly/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cachefly/list.json) - List of known CacheFly IP address ranges - CacheFly IP address ranges (https://cachefly.cachefly.net/ips/cdn.txt)
- [captive-portals/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/captive-portals/list.json) - Captive Portal Detection Hostnames - Hostnames used by different desktop and mobile device operating systems for captive portal detection as documented by the Wireless Broadband Alliance.
- [cdn77/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cdn77/list.json) - List of known CDN77 IP address ranges - CDN77 IP address ranges (https://prefixlists.tools.cdn77.com/public_lmax_prefixes.json)
- [censys-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/censys-scanning/list.json) - Censys IP Ranges Used for Scanning - List containing IP's associated with Censys scanning [https://support.censys.io/hc/en-us/articles/360043177092-Opt-Out-of-Data-Collection#Can_I_opt_out_of_Censys_data_collection?]
- [cert_pl-artemis-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cert_pl-artemis-scanning/list.json) - CERT Polska Artemis scanner IP addresses - Scanner IP addresses published by CERT Polska (https://wiedza.cert.pl/systemy-cert-polska/uslugi/artemis/#jak-moge-powiazac-aktywnosc-w-moich-systemach-ze-skanowaniem-prowadzonym-przez-cert-polska)
- [check-host-net/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/check-host-net/list.json) - List of known check-host.net IP address ranges - check-host IP addresses (https://check-host.net/nodes/ips)
- [circl-security-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/circl-security-scanning/list.json) - CIRCL IP address used for security scanning - CIRCL IP address to conducting non-intrusive security scans on Luxembourg IP addresses
- [circl-ssh-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/circl-ssh-scanning/list.json) - CIRCL IP address used for SSH scanning - CIRCL IP address to conducting non-intrusive SSH scans
- [cisco_top1000/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cisco_top1000/list.json) - Top 1000 websites from Cisco Umbrella - Event contains one or more entries from the top 1000 of the most used websites (Cisco Umbrella).
- [cisco_top10k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cisco_top10k/list.json) - Top 10 000 websites from Cisco Umbrella - Event contains one or more entries from the top 10 000 of the most used websites (Cisco Umbrella).
- [cisco_top20k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cisco_top20k/list.json) - Top 20 000 websites from Cisco Umbrella - Event contains one or more entries from the top 20 000 of the most used websites (Cisco Umbrella).
- [cisco_top5k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cisco_top5k/list.json) - Top 5000 websites from Cisco Umbrella - Event contains one or more entries from the top 5000 of the most used websites (Cisco Umbrella).
- [cloudflare-top100k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top100k/list.json) - Top 100,000 domains from Cloudflare Radar - List of top 100,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top10k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top10k/list.json) - Top 10,000 domains from Cloudflare Radar - List of top 10,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top1k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top1k/list.json) - Top 1,000 domains from Cloudflare Radar - List of top 1,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top1m/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top1m/list.json) - Top 1,000,000 domains from Cloudflare Radar - List of top 1,000,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top200/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top200/list.json) - Top 200 domains from Cloudflare Radar - List of top 200 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top200k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top200k/list.json) - Top 200,000 domains from Cloudflare Radar - List of top 200,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top20k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top20k/list.json) - Top 20,000 domains from Cloudflare Radar - List of top 20,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top2k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top2k/list.json) - Top 2,000 domains from Cloudflare Radar - List of top 2,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top500k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top500k/list.json) - Top 500,000 domains from Cloudflare Radar - List of top 500,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top50k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top50k/list.json) - Top 50,000 domains from Cloudflare Radar - List of top 50,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare-top5k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare-top5k/list.json) - Top 5,000 domains from Cloudflare Radar - List of top 5,000 domains from Cloudflare Radar (https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/)
- [cloudflare/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cloudflare/list.json) - List of known Cloudflare IP ranges - List of known Cloudflare IP ranges (https://www.cloudflare.com/ips/)
- [coalition-signals-intelligence-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/coalition-signals-intelligence-nt-scanning/list.json) - Coalition signals intelligence IP Ranges Used for Scanning - List containing IP's associated with the Coalition signals intelligence scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [common-contact-emails/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/common-contact-emails/list.json) - Common contact e-mail addresses - A list of commonly used abuse and contact e-mail addresses, including the ones denoted in RFC2142.
- [common-ioc-false-positive/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/common-ioc-false-positive/list.json) - List of known hashes with common false-positives (based on Florian Roth input list) - Event contains one or more entries with common false-positives
- [covid-19-cyber-threat-coalition-whitelist/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/covid-19-cyber-threat-coalition-whitelist/list.json) - Covid-19 Cyber Threat Coalition's Whitelist - The Cyber Threat Coalition's whitelist of COVID-19 related websites.
- [covid-19-krassi-whitelist/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/covid-19-krassi-whitelist/list.json) - Covid-19 Krassi's Whitelist - Krassimir's Covid-19 whitelist of known good Covid-19 related websites.
- [covid/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/covid/list.json) - Valid covid-19 related domains - Maintained using different lists (such as Jaime Blasco's and Krassimir's lists).
- [crl-hostname/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/crl-hostname/list.json) - CRL and OCSP domains - Domains that belongs to CRL or OCSP
- [crl-ip/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/crl-ip/list.json) - CRL and OCSP IP addresses - IP addresses that belongs to CRL or OCSP
- [cybergreen-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cybergreen-nt-scanning/list.json) - Cybergreen IP Ranges Used for Scanning - List containing IP's associated with the Cybergreen scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2025/12/10
- [cyberresilience-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cyberresilience-nt-scanning/list.json) - Cyberresilience IP Ranges Used for Scanning - List containing IP's associated with the Cyberresilience scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [cypex-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/cypex-nt-scanning/list.json) - Cypex IP Ranges Used for Scanning - List containing IP's associated with the Cypex scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/04/09
- [datacenter-ipv4/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/datacenter-ipv4/list.json) - List of known IPv4 networks belonging to datacenters and VPN providers - IPv4 networks belonging to datacenters and VPN providers, from https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/datacenter/ipv4.txt
- [datacenter-ipv6/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/datacenter-ipv6/list.json) - List of known IPv6 networks belonging to datacenters and VPN providers - IPv6 networks belonging to datacenters and VPN providers, from https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/datacenter/ipv6.txt
- [dax30/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/dax30/list.json) - List of known dax30 webpages - Event contains one or more entries of known dax30 webpages
- [digitalocean/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/digitalocean/list.json) - List of known DigitalOcean IP address ranges - DigitalOcean IP address ranges, from their published RFC 8805 geofeed (https://digitalocean.com/geo/google.csv)
- [digitalside/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/digitalside/list.json) - OSINT.DigitalSide.IT Warning List - OSINT DigitalSide Threat-Intel Repository - MISP Warninglist - List of domains should be marked as false positive in the related MISP event with IDS attribute not flagged
- [disposable-email/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/disposable-email/list.json) - List of disposable email domains - List of disposable email domains
- [dynamic-dns/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/dynamic-dns/list.json) - List of known dynamic DNS domains - Event contains one or more entries of known dynamic DNS domains.
- [eicar.com/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/eicar.com/list.json) - List of hashes for EICAR test virus - Event contains one or more entries based on hashes for EICAR test virus
- [empty-hashes/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/empty-hashes/list.json) - List of known hashes for empty files - Event contains one or more entries of empty files based on known hashed
- [f6-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/f6-nt-scanning/list.json) - F6 IP Ranges Used for Scanning - List containing IP's associated with the F6 scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [fastly/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/fastly/list.json) - List of known Fastly IP address ranges - Fastly IP address ranges (https://api.fastly.com/public-ip-list)
- [findip-host/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/findip-host/list.json) - List of known hostname used for querying your source IP. This can be used as exclusion for your Passive DNS lookup. - Event contains one or more entries of known hostname querying your source IP.
- [fofa-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/fofa-scanning/list.json) - FOFA Search Engine (fofa.info) IP ranges used for scanning - Published source ranges of the internet-wide scanning organisation FOFA Search Engine (fofa.info), as tracked by https://github.com/OpenFilters/internet-scanners
- [gcore/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/gcore/list.json) - List of known Gcore CDN IP address ranges - Gcore CDN IP address ranges (https://api.gcore.com/cdn/public-net-list)
- [github/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/github/list.json) - List of known GitHub IP ranges (https://api.github.com/meta) - GitHub IP address ranges (https://api.github.com/meta)
- [google-chrome-crux-1million/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/google-chrome-crux-1million/list.json) - google-chrome-crux-1million - Cached Chrome Top Million Websites - top 1 million
- [google-gcp/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/google-gcp/list.json) - List of known GCP (Google Cloud Platform) IP address ranges - GCP (Google Cloud Platform) IP address ranges (https://www.gstatic.com/ipranges/cloud.json)
- [google-gmail-sending-ips/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/google-gmail-sending-ips/list.json) - List of known Gmail sending IP ranges - List of known Gmail sending IP ranges (https://support.google.com/a/answer/27642?hl=en)
- [google/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/google/list.json) - List of known google domains - Event contains one or more entries of known google domains, merged from Google's own supported_domains list, the nickspaargaren/no-google community blocklist, and the v2fly domain-list-community 'google' data set.
- [googlebot/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/googlebot/list.json) - List of known Googlebot IP ranges (https://developers.google.com/search/apis/ipranges/googlebot.json) - Google Bot IP address ranges (https://developers.google.com/search/apis/ipranges/googlebot.json)
- [icloud-private-relay/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/icloud-private-relay/list.json) - List of known iCloud Private Relay egress IP address ranges - iCloud Private Relay egress IP address ranges (https://developer.apple.com/support/prepare-your-network-for-icloud-private-relay/)
- [imperva/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/imperva/list.json) - List of known Imperva (Incapsula) IP address ranges - Imperva (Incapsula) IP address ranges (https://my.imperva.com/api/integration/v1/ips)
- [infrawatch-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/infrawatch-scanning/list.json) - Infrawatch (infrawat.ch / infrawatch.com / infrawatch.app) IP ranges used for scanning - Published source ranges of the internet-wide scanning organisation Infrawatch (infrawat.ch / infrawatch.com / infrawatch.app), as tracked by https://github.com/OpenFilters/internet-scanners
- [internet-census-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/internet-census-nt-scanning/list.json) - Internet census IP Ranges Used for Scanning - List containing IP's associated with the Internet census scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [internetcleanup-scanner/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/internetcleanup-scanner/list.json) - List of published IP address ranges for Internet Cleanup Foundation scanners - Internet Cleanup Foundation scaninfo (https://internetcleanup.foundation/scaninfo/)
- [intrinsec-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/intrinsec-nt-scanning/list.json) - Intrinsec IP Ranges Used for Scanning - List containing IP's associated with the Intrinsec scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [ipinfo-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/ipinfo-nt-scanning/list.json) - Ipinfo IP Ranges Used for Scanning - List containing IP's associated with the Ipinfo scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [ipip-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/ipip-nt-scanning/list.json) - Ipip IP Ranges Used for Scanning - List containing IP's associated with the Ipip scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [ipv6-linklocal/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/ipv6-linklocal/list.json) - List of IPv6 link local blocks - Event contains one or more entries part of the IPv6 link local prefix (RFC 4291)
- [link-in-bio/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/link-in-bio/list.json) - List of known link in Bio domains - Event contains one or more entries of known Link in bio domains. Those shorten links are a reference to a list of links.
- [linode/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/linode/list.json) - List of known Linode (Akamai Connected Cloud) IP address ranges - Linode (Akamai Connected Cloud) IP address ranges, from their published RFC 8805 geofeed (https://geoip.linode.com/)
- [lots-project/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/lots-project/list.json) - List of LOTS (Living Off Trusted Sites) Project Domains - List of popular legitimate domains from LOTS (Living Off Trusted Sites) Project used to conduct phishing, C&C, exfiltration or downloading tools to evade detection
- [majestic_million/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/majestic_million/list.json) - Top 10000 websites from Majestic Million - Event contains one or more entries from the top 10000 of the most used websites (Majestic Million).
- [mandiantasm-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/mandiantasm-scanning/list.json) - Mandiant ASM / GTI (mandiant.com) IP ranges used for scanning - Published source ranges of the internet-wide scanning organisation Mandiant ASM / GTI (mandiant.com), as tracked by https://github.com/OpenFilters/internet-scanners
- [majestic_million/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/majestic_million/list.json) - Top 10000 websites from Majestic Million - Event contains one or more entries from the top 10K of the most used websites (Majestic Million).
- [microsoft-attack-simulator/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-attack-simulator/list.json) - List of known Office 365 Attack Simulator used for phishing awareness campaigns - Office 365 URLs and IP address ranges used for their attack simulator in Office 365 Threat Intelligence
- [microsoft-azure-appid/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-azure-appid/list.json) - List of Azure Applicaiton IDs - List of Azure Application IDs (https://learn.microsoft.com/en-us/troubleshoot/azure/active-directory/verify-first-party-apps-sign-in)
- [microsoft-azure-china/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-azure-china/list.json) - List of known Microsoft Azure China Datacenter IP Ranges - Microsoft Azure China Datacenter IP Ranges
- [microsoft-azure-germany/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-azure-germany/list.json) - List of known Microsoft Azure Germany Datacenter IP Ranges - Microsoft Azure Germany Datacenter IP Ranges
- [microsoft-azure-us-gov/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-azure-us-gov/list.json) - List of known Microsoft Azure US Government Cloud Datacenter IP Ranges - Microsoft Azure US Government Cloud Datacenter IP Ranges
- [microsoft-azure/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-azure/list.json) - List of known Microsoft Azure Datacenter IP Ranges - Microsoft Azure Datacenter IP Ranges
- [microsoft-mdca-proxy/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-mdca-proxy/list.json) - List of known Microsoft Defender for Cloud Apps (MDCA/MCAS) proxy hostnames - Microsoft Defender for Cloud Apps (MDCA/MCAS) hostnames (https://learn.microsoft.com/en-us/defender-cloud-apps/troubleshooting-proxy-url)
- [microsoft-office365-cn/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-office365-cn/list.json) - List of known Office 365 IP address ranges in China - Office 365 IP address ranges in China
- [microsoft-office365-ip/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-office365-ip/list.json) - List of known Office 365 IP address ranges - Office 365 IP address ranges
- [microsoft-office365/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-office365/list.json) - List of known Office 365 URLs - Office 365 URLs and IP address ranges
- [microsoft-win10-connection-endpoints/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft-win10-connection-endpoints/list.json) - List of known Windows 10 connection endpoints - Event contains one or more entries of known Windows 10 connection endpoints (https://docs.microsoft.com/en-us/windows/privacy/manage-windows-endpoints)
- [microsoft/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/microsoft/list.json) - List of known microsoft domains - Event contains one or more entries of known microsoft domains
- [modat-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/modat-nt-scanning/list.json) - Modat IP Ranges Used for Scanning - List containing IP's associated with the Modat scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [modat-scanner/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/modat-scanner/list.json) - List of published IP address ranges for Modat Scanner - Modat Scanner (https://www.modat.io/)
- [moz-top500/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/moz-top500/list.json) - Top 500 domains and pages from https://moz.com/top500 - Event contains one or more entries from the top 500 of the most used domains from Moz.
- [mozilla-CA/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/mozilla-CA/list.json) - Fingerprint of trusted CA certificates - Fingerprint of trusted CA certificates taken from Mozilla's lists at https://wiki.mozilla.org/CA
- [mozilla-IntermediateCA/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/mozilla-IntermediateCA/list.json) - Fingerprint of known intermediate of trusted certificates - Fingerprint of known intermediate of trusted certificates taken from Mozilla's lists at https://wiki.mozilla.org/CA
- [netapi-top10k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/netapi-top10k/list.json) - Top 10K most popular websites from NetAPI - Event contains one or more entries from the top 10K of the NetAPI Top 1M (https://netapi.com/top-1-mln-websites/), a daily ranking of the most popular websites as registrable domains, published under CC BY 4.0.
- [netapi-top1k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/netapi-top1k/list.json) - Top 1K most popular websites from NetAPI - Event contains one or more entries from the top 1K of the NetAPI Top 1M (https://netapi.com/top-1-mln-websites/), a daily ranking of the most popular websites as registrable domains, published under CC BY 4.0.
- [netapi-top1m/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/netapi-top1m/list.json) - Top 1,000,000 most popular websites from NetAPI - Event contains one or more entries from the NetAPI Top 1M (https://netapi.com/top-1-mln-websites/), a daily ranking of the 1,000,000 most popular websites as registrable domains, published under CC BY 4.0.
- [multicast/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/multicast/list.json) - List of RFC 5771 multicast CIDR blocks - Event contains one or more entries part of the RFC 5771 multicast CIDR blocks
- [netsecscan-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/netsecscan-nt-scanning/list.json) - Netsecscan IP Ranges Used for Scanning - List containing IP's associated with the Netsecscan scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2025/12/10
- [netsecscan-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/netsecscan-scanning/list.json) - NetSecScan IP-Ranges, pot. used for Scanning - _List of NetSecScan.net scanners _
- [nioc-filehash/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/nioc-filehash/list.json) - List of known hashes for benign files - Event contains one or more benign files based on known hashes, see https://github.com/RichieB2B/nioc
- [onyphe-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/onyphe-nt-scanning/list.json) - Onyphe IP Ranges Used for Scanning - List containing IP's associated with the Onyphe scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [onyphe-scanner/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/onyphe-scanner/list.json) - List of published IP address ranges for Onyphe Scanner - Onyphe Scanner (https://www.onyphe.io/)
- [openai-gptbot/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/openai-gptbot/list.json) - List of known IP address ranges for OpenAI GPT crawler bot - OpenAI gptbot crawler (https://openai.com/gptbot.json)
- [oracle-oci/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/oracle-oci/list.json) - List of known Oracle Cloud Infrastructure (OCI) IP address ranges - Oracle Cloud Infrastructure (OCI) IP address ranges (https://docs.oracle.com/en-us/iaas/Content/General/Concepts/addressranges.htm)
- [ovh-cluster/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/ovh-cluster/list.json) - List of known OVH Cluster IPs - OVH Cluster IP address (https://docs.ovhcloud.com/en/guides/web-cloud/web-hosting/clusters-and-shared-hosting-ip)
- [palo-alto-networks-cortex-cloud/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/palo-alto-networks-cortex-cloud/list.json) - List of known Palo Alto Cortex Cloud IP ranges - Palo Alto Cortex Cloud IP address ranges (https://docs.ovhcloud.com/en/guides/web-cloud/web-hosting/clusters-and-shared-hosting-ip)
- [palo-alto-networks-cortex-xpanse/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/palo-alto-networks-cortex-xpanse/list.json) - List of known IP address ranges for Palo Alto Networks Cortex Xpanse - Palo Alto Networks Cortex Xpanse (https://docs-cortex.paloaltonetworks.com/r/1/Cortex-Xpanse/Scanning-activity)
- [parking-domain-ns/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/parking-domain-ns/list.json) - Parking domains name server - List of parking domain's name server
- [parking-domain/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/parking-domain/list.json) - Parking domains - List of parking domain's ip adresses
- [phone_numbers/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/phone_numbers/list.json) - Unattributed phone number. - Numbers that cannot be attributed because they reserved for different purposes.
- [probethenet-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/probethenet-nt-scanning/list.json) - Probethenet IP Ranges Used for Scanning - List containing IP's associated with the Probethenet scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/07/08
- [public-dns-hostname/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/public-dns-hostname/list.json) - List of known public DNS resolvers expressed as hostname - Event contains one or more public DNS resolvers (expressed as hostname) as attribute with an IDS flag set
- [public-dns-v4/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/public-dns-v4/list.json) - List of known IPv4 public DNS resolvers - Event contains one or more public IPv4 DNS resolvers as attribute with an IDS flag set
- [public-dns-v6/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/public-dns-v6/list.json) - List of known IPv6 public DNS resolvers - Event contains one or more public IPv6 DNS resolvers as attribute with an IDS flag set
- [public-ipfs-gateways/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/public-ipfs-gateways/list.json) - List of known public IPFS gateways - Event contains one or more entries of known public IPFS gateways
- [rapid7-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/rapid7-nt-scanning/list.json) - Rapid7 IP Ranges Used for Scanning - List containing IP's associated with the Rapid7 scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [research-scanner-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/research-scanner-nt-scanning/list.json) - Research scanner IP Ranges Used for Scanning - List containing IP's associated with the Research scanner scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [rfc1918/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/rfc1918/list.json) - List of RFC 1918 CIDR blocks - Event contains one or more entries part of the private network CIDR blocks (RFC 1918)
- [rfc3849/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/rfc3849/list.json) - List of RFC 3849 CIDR blocks - Event contains one or more entries part of the IPv6 documentation prefix (RFC 3849)
- [rfc5735/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/rfc5735/list.json) - List of RFC 5735 CIDR blocks - Event contains one or more entries part of the Special Use IPv4 Addresses CIDR blocks (RFC 5735)
- [rfc6598/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/rfc6598/list.json) - List of RFC 6598 CIDR blocks - Event contains one or more entries part of the Shared Address Space CIDR blocks (RFC 6598)
- [rfc6761/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/rfc6761/list.json) - List of RFC 6761 Special-Use Domain Names - Event contains one or more entries part of the Special-Use Domain Names (RFC 6761)
- [second-level-tlds/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/second-level-tlds/list.json) - Second level TLDs as known by Mozilla Foundation - Event contains one or more second level TLDs as attribute with an IDS flag set.
- [security-provider-blogpost/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/security-provider-blogpost/list.json) - List of known security providers/vendors blog domain - Event contains one or more entries of known security providers/vendors blog domain with an IDS flag set
- [shadowforce-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/shadowforce-nt-scanning/list.json) - Shadowforce IP Ranges Used for Scanning - List containing IP's associated with the Shadowforce scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [shadowforce-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/shadowforce-scanning/list.json) - Shadowforce IP-Ranges, pot. used for Scanning - _List of shadowforce.io scanners _
- [shadowserver-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/shadowserver-nt-scanning/list.json) - Shadowserver IP Ranges Used for Scanning - List containing IP's associated with the Shadowserver scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/07/08
- [shadowserver/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/shadowserver/list.json) - Shadowserver IP-Ranges, pot. used for Scanning - List of Shadowserver IP-Ranges. Potentially associated with Shadowserver scans. based on [https://bgp.he.net/search?search%5Bsearch%5D=shadowserver&commit=Search]
- [shodan-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/shodan-nt-scanning/list.json) - Shodan IP Ranges Used for Scanning - List containing IP's associated with the Shodan scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [shodan-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/shodan-scanning/list.json) - Shodan IP-Ranges, pot. used for Scanning - _List of Shodan.io scanners _
- [sinkholes/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/sinkholes/list.json) - List of known sinkholes - List of known sinkholes
- [skipa-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/skipa-nt-scanning/list.json) - Skipa IP Ranges Used for Scanning - List containing IP's associated with the Skipa scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/03/13
- [smtp-receiving-ips/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/smtp-receiving-ips/list.json) - List of known SMTP receiving IP addresses - List of IP addresses for known SMTP servers.
- [smtp-sending-ips/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/smtp-sending-ips/list.json) - List of known SMTP sending IP ranges - List of IP ranges for known SMTP servers.
- [snowflake/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/snowflake/list.json) - List of known Snowflake domains - Domains used by the Snowflake data platform for account, Snowsight and app hostnames (https://docs.snowflake.com/en/sql-reference/functions/system_allowlist). Account hostnames are customer-chosen and can contain words that resemble brand names.
- [stackpath/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/stackpath/list.json) - List of known Stackpath CDN IP ranges - List of known Stackpath (Highwinds) CDN IP ranges (https://support.stackpath.com/hc/en-us/articles/360001091666-Whitelist-CDN-WAF-IP-Blocks)
- [stretchoid-nt-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/stretchoid-nt-scanning/list.json) - Stretchoid IP Ranges Used for Scanning - List containing IP's associated with the Stretchoid scanners. This scanner CIDR range is extracted from CIRCL Network Telescope analysis on 2026/08/10
- [stretchoid-scanning/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/stretchoid-scanning/list.json) - Stretchoid (stretchoid.com) IP ranges used for scanning - Published source ranges of the internet-wide scanning organisation Stretchoid (stretchoid.com), as tracked by https://github.com/OpenFilters/internet-scanners
- [sucuri/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/sucuri/list.json) - List of known Sucuri (Website Firewall) IP address ranges - Sucuri Website Firewall IP address ranges, scraped from https://docs.sucuri.net/website-firewall/sucuri-firewall-troubleshooting-guide/ (no machine-readable API is published)
- [telegram-ips/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/telegram-ips/list.json) - List of known Telegram IP address ranges - Telegram IP address ranges (https://core.telegram.org/resources/cidr.txt)
- [tenable-cloud-ipv4/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/tenable-cloud-ipv4/list.json) - List of known Tenable Cloud Sensors IPv4 - Tenable IPv4 Cloud Sensor addresses used for scanning Internet-facing infrastructure
- [tenable-cloud-ipv6/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/tenable-cloud-ipv6/list.json) - List of known Tenable Cloud Sensors IPv6 - Tenable IPv6 Cloud Sensor addresses used for scanning Internet-facing infrastructure
- [ti-falsepositives/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/ti-falsepositives/list.json) - Hashes that are often included in IOC lists but are false positives. - Hashes that are often included in IOC lists but are false positives.
- [tlds/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/tlds/list.json) - TLDs as known by IANA - Event contains one or more TLDs as attribute with an IDS flag set
- [tor-exit-nodes/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/tor-exit-nodes/list.json) - List of known Tor exit nodes - Specialized list of IPv4 addresses belonging to Tor exit nodes, from https://github.com/X4BNet/lists_torexit
- [tranco/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/tranco/list.json) - Top 1,000,000 most-used sites from Tranco - Event contains one or more entries from the top 1,000,000 most-used sites (https://tranco-list.eu/).
- [tranco10k/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/tranco10k/list.json) - Top 10K most-used sites from Tranco - Event contains one or more entries from the top 10K most-used sites (https://tranco-list.eu/).
- [umbrella-blockpage-hostname/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/umbrella-blockpage-hostname/list.json) - cisco-umbrella-blockpage-hostname - Umbrella blockpage hostnames
- [umbrella-blockpage-v4/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/umbrella-blockpage-v4/list.json) - cisco-umbrella-blockpage-ipv4 - Cisco Umbrella blockpage in IPv4
- [umbrella-blockpage-v6/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/umbrella-blockpage-v6/list.json) - cisco-umbrella-blockpage-ipv6 - Cisco Umbrella blockpage in IPv6
- [umich-cse-connection-attempts/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/umich-cse-connection-attempts/list.json) - University of Michigan CSE connection-attempt network ranges - University of Michigan Computer Science and Engineering connection attempts page (https://cse.engin.umich.edu/about/resources/connection-attempts/)
- [university_domains/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/university_domains/list.json) - University domains - List of University domains from https://raw.githubusercontent.com/Hipo/university-domains-list/master/world_universities_and_domains.json
- [url-shortener/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/url-shortener/list.json) - List of known URL Shorteners domains - Event contains one or more entries of known Shorteners domains
- [vpn-ipv4/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/vpn-ipv4/list.json) - List of known IPv4 networks belonging to common VPN providers - IPv4 networks belonging to common VPN providers, from https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/vpn/ipv4.txt
- [vpn-ipv6/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/vpn-ipv6/list.json) - List of known IPv6 networks belonging to common VPN providers - IPv6 networks belonging to common VPN providers, from https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/vpn/ipv6.txt
- [whats-my-ip/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/whats-my-ip/list.json) - List of known domains to know external IP - Event contains one or more entries of known 'what's my ip' domains
- [wikimedia/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/wikimedia/list.json) - List of known Wikimedia address ranges - Wikimedia address ranges (https://wikitech.wikimedia.org/w/api.php?action=parse&page=IP_and_AS_allocations&format=json&prop=wikitext)
- [windows-binary-hashes/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/windows-binary-hashes/list.json) - List of known hashes for Windows binaries - List of known Windows binaries based on hashes from winbindex (https://github.com/m417z/winbindex)
- [zscaler/list.json](https://github.com/MISP/misp-warninglists/blob/main/lists/zscaler/list.json) - List of known Zscaler IP address ranges - Zscaler IP address ranges (https://config.zscaler.com/api/zscaler.net/hubs/cidr/json/recommended)

# Format of a warning list

https://github.com/MISP/misp-warninglists#format-of-a-warning-list

```
{
  "name": "List of known public DNS resolvers",
  "version": 1,
  "description": "Event contains one or more public DNS resolvers as attribute with an IDS flag set",
  "matching_attributes": [
    "ip-src",
    "ip-dst"
  ],
  "list": [
    "8.8.8.8",
    "8.8.4.4",
    "208.67.222.222",
    "208.67.220.220",
    "195.46.39.39",
    "195.46.39.40"
  ]
}
```

If matching_attributes are not set, the list is matched against any type of attributes.

## type of warning list

https://github.com/MISP/misp-warninglists#type-of-warning-list

- string (default) - perfect match of a string in the warning list against matching attributes
- substring - substring matching of a string in the warning list against matching attributes
- hostname - hostname matching (e.g. domain matching from URL) of a string in the warning list against matching attributes
- cidr - IP or CDIR block matching in the warning list against matching attributes
- regex - regex matching of a string matching attributes

## category of warning list

https://github.com/MISP/misp-warninglists#category-of-warning-list

The optional category field states what a hit on the list means:

- false_positive (default) - the value is very unlikely to be the indicator itself (e.g. RFC1918 addresses, public DNS resolvers, popular domains); reports of it are usually extraction or logging artifacts.
- known - the value belongs to shared or multi-tenant infrastructure (e.g. cloud and CDN ranges, URL shorteners, dynamic DNS, VPN providers, research scanners). A report naming it as malicious can still be true, but acting on it (blocking, takedown) will also hit unrelated users of the same infrastructure.

# Processing warning lists in python

https://github.com/MISP/misp-warninglists#processing-warning-lists-in-python

The X4BNet-based vpn-ipv4 and vpn-ipv6 lists use the known VPN networks feed. The broader datacenter-ipv4 and datacenter-ipv6 lists include both datacenters and VPN providers. Enable the datacenter lists as well when the previous combined VPN and datacenter coverage is needed. Running python3 tools/generate-vpn.py updates all four lists from X4BNet's output/vpn/ and output/datacenter/ feeds.

See [PyMISPWarningLists](https://github.com/MISP/PyMISPWarningLists) for a python interface to warning lists.

# License

https://github.com/MISP/misp-warninglists#license

MISP warning-lists are licensed under [CC0 1.0 Universal (CC0 1.0)](https://creativecommons.org/publicdomain/zero/1.0/) - Public Domain Dedication. If a specific author of a warning-list (or associated source) wants to license it under a different license, a pull request can be requested.

The X4BNet-derived VPN and datacenter data retain their upstream [MIT license notice](https://github.com/MISP/misp-warninglists/blob/main/doc/licenses/X4BNet-lists_vpn.txt).
