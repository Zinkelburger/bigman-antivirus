---
url: "https://github.com/badkeys/badkeys"
title: "GitHub - badkeys/badkeys: Tool to find common vulnerabilities in cryptographic public keys"
site: "GitHub"
captured: "2026-12-22T07:59:39Z"
via: "live"
sha256: "5168ed0d8403034401901946f841240b89b4bc7dc2cf4774df5242ffbd42c5ce"
wayback: "https://web.archive.org/web/20261206070241/https://github.com/badkeys/badkeys"
cited_in:
  - "docs/research/open-source-projects.md"
---

# GitHub - badkeys/badkeys: Tool to find common vulnerabilities in cryptographic public keys

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://github.com/badkeys/badkeys>
> Snapshot: <https://web.archive.org/web/20261206070241/https://github.com/badkeys/badkeys>

## Repository navigation

[badkeys](https://github.com/badkeys/badkeys)

Public

- [Notifications](https://github.com/login?return_to=%2Fbadkeys%2Fbadkeys)
- [Fork (33)](https://github.com/login?return_to=%2Fbadkeys%2Fbadkeys)
- [Star (436)](https://github.com/login?return_to=%2Fbadkeys%2Fbadkeys)

## About

Tool to find common vulnerabilities in cryptographic public keys

[badkeys.info/](https://badkeys.info/)

### Topics

[cryptography](https://github.com/topics/cryptography)[publickey](https://github.com/topics/publickey)[rsa](https://github.com/topics/rsa)[security](https://github.com/topics/security)

### Resources

[Readme](https://github.com/badkeys/badkeys#readme-ov-file)

[MIT license](https://github.com/badkeys/badkeys#MIT-1-ov-file)

### Security policy

[Security policy](https://github.com/badkeys/badkeys#security-ov-file)

[Activity](https://github.com/badkeys/badkeys/activity)

[Custom properties](https://github.com/badkeys/badkeys/custom-properties)

### Stars

436 stars

### Watchers

11 watching

### Forks

[33 forks](https://github.com/badkeys/badkeys/forks)

[Report repository](https://github.com/contact/report-content?content_url=https%3A%2F%2Fgithub.com%2Fbadkeys%2Fbadkeys&report=badkeys+%28user%29)

[Branches](https://github.com/badkeys/badkeys/branches)[Tags](https://github.com/badkeys/badkeys/tags)

https://github.com/badkeys/badkeys/brancheshttps://github.com/badkeys/badkeys/tags

## Latest commit

## History

[399 Commits](https://github.com/badkeys/badkeys/commits/main/)

https://github.com/badkeys/badkeys/commits/main/

## Folders and files

| Name | Name |

Last commit message

|

Last commit date

|

[.github/workflows](https://github.com/badkeys/badkeys/tree/main/.github/workflows)

|

[.github/workflows](https://github.com/badkeys/badkeys/tree/main/.github/workflows)

|

|

|

[badkeys](https://github.com/badkeys/badkeys/tree/main/badkeys)

|

[badkeys](https://github.com/badkeys/badkeys/tree/main/badkeys)

|

|

|

[docs](https://github.com/badkeys/badkeys/tree/main/docs)

|

[docs](https://github.com/badkeys/badkeys/tree/main/docs)

|

|

|

[fuzzing](https://github.com/badkeys/badkeys/tree/main/fuzzing)

|

[fuzzing](https://github.com/badkeys/badkeys/tree/main/fuzzing)

|

|

|

[tests](https://github.com/badkeys/badkeys/tree/main/tests)

|

[tests](https://github.com/badkeys/badkeys/tree/main/tests)

|

|

|

[.gitignore](https://github.com/badkeys/badkeys/blob/main/.gitignore)

|

[.gitignore](https://github.com/badkeys/badkeys/blob/main/.gitignore)

|

|

|

[LICENSE](https://github.com/badkeys/badkeys/blob/main/LICENSE)

|

[LICENSE](https://github.com/badkeys/badkeys/blob/main/LICENSE)

|

|

|

[README.md](https://github.com/badkeys/badkeys/blob/main/README.md)

|

[README.md](https://github.com/badkeys/badkeys/blob/main/README.md)

|

|

|

[SECURITY.md](https://github.com/badkeys/badkeys/blob/main/SECURITY.md)

|

[SECURITY.md](https://github.com/badkeys/badkeys/blob/main/SECURITY.md)

|

|

|

[badkeys-cli](https://github.com/badkeys/badkeys/blob/main/badkeys-cli)

|

[badkeys-cli](https://github.com/badkeys/badkeys/blob/main/badkeys-cli)

|

|

|

[pyproject.toml](https://github.com/badkeys/badkeys/blob/main/pyproject.toml)

|

[pyproject.toml](https://github.com/badkeys/badkeys/blob/main/pyproject.toml)

|

|

|

[requirements.txt](https://github.com/badkeys/badkeys/blob/main/requirements.txt)

|

[requirements.txt](https://github.com/badkeys/badkeys/blob/main/requirements.txt)

|

|

|

[runpyci.sh](https://github.com/badkeys/badkeys/blob/main/runpyci.sh)

|

[runpyci.sh](https://github.com/badkeys/badkeys/blob/main/runpyci.sh)

|

|

|

## Repository files navigation

# badkeys

https://github.com/badkeys/badkeys#badkeys

Tool and library to check cryptographic public keys for known vulnerabilities

# what?

https://github.com/badkeys/badkeys#what

badkeys checks public keys in various formats for known vulnerabilities. A web version can be found at [badkeys.info](https://badkeys.info/).

# install

https://github.com/badkeys/badkeys#install

badkeys can be installed [via pip](https://pypi.org/project/badkeys/):

```
pip3 install badkeys

```

You may want to use a virtual environment. For details about different installation options, please [check the official Python documentation](https://packaging.python.org/en/latest/tutorials/installing-packages/). Alternatively, you can directly call ./badkeys-cli directly from the git repository.

You can find an overview of [badkeys packages for Linux distributions and other operating systems on Repology](https://repology.org/project/badkeys/versions).

# usage

https://github.com/badkeys/badkeys#usage

Before using badkeys, you need to download the blocklist data:

```
badkeys --update-bl

```

After that, you can call badkeys and pass files with cryptographic public keys as the parameter:

```
badkeys test.crt my.key

```

It will automatically try to detect the file format. Supported are public and private keys in PEM format (both PKCS #1 and PKCS #8), X.509 certificates, certificate signing requests (CSRs) and SSH public keys. You can find some test keys in the tests/data directory.

By default, badkeys will only output information about vulnerable keys, meaning no output will be generated if no vulnerabilities are found. The -a parameter creates output for all keys.

The command line tool will return 0 if keys were scanned, no errors occurred, and no vulnerabilities were detected. It returns 1 for application errors, 2 if any input could not be scanned (parser errors, unsupported key types, files without a key), and 4 if a vulnerable key was found. Return codes can be combined as a bitmask. (E.g., 2|4=6 indicates that some keys were vulnerable and some could not be scanned.)

# scanning

https://github.com/badkeys/badkeys#scanning

badkeys can scan SSH and TLS hosts and automatically check their public keys. This can be enabled with the parameters -s (SSH) and -t (TLS). By default, SSH will be scanned on port 22 and TLS will be scanned on several ports for common protocols (https/443, smtps/465, ldaps/636, ftps/990, imaps/993, pop3s/995 and 8443, which is commonly used as a non-standard https port).

Alternative ports can be configured with --tls-ports and --ssh-ports.

TLS and SSH scanning can be combined:

```
badkeys -ts example.org

```

Note that the scanning modes have limitations. It is often more desirable to use other tools to collect TLS/SSH keys and scan them locally with badkeys.

SSH scanning needs [paramiko](https://www.paramiko.org/) as an additional dependency.

TLS scanning can't detect multiple certificates on one host (e.g. ECDSA and RSA). This is a [limitation of Python's ssl.get_server_certificate() function](https://bugs.python.org/issue31892).

# Python module and API

https://github.com/badkeys/badkeys#python-module-and-api

badkeys can also be used as a Python module. However, currently the software is in beta state and the API may change regularly.

# about

https://github.com/badkeys/badkeys#about

badkeys was written by [Hanno Böck](https://hboeck.de).

This work was initially funded in 2022 by Industriens Fond through the CIDI project (Cybersecure IoT in Danish Industry) and the [Center for Information Security and Trust (CISAT)](https://cisat.dk/) at the IT University of Copenhagen, Denmark. In 2025/2026, [badkeys was supported by NLnet's NGI0 Core Fund](https://nlnet.nl/project/badkeys).

## About

Tool to find common vulnerabilities in cryptographic public keys

[badkeys.info/](https://badkeys.info/)

### Topics

[cryptography](https://github.com/topics/cryptography)[publickey](https://github.com/topics/publickey)[rsa](https://github.com/topics/rsa)[security](https://github.com/topics/security)

### Resources

[Readme](https://github.com/badkeys/badkeys#readme-ov-file)

[MIT license](https://github.com/badkeys/badkeys#MIT-1-ov-file)

### Security policy

[Security policy](https://github.com/badkeys/badkeys#security-ov-file)

[Activity](https://github.com/badkeys/badkeys/activity)

[Custom properties](https://github.com/badkeys/badkeys/custom-properties)

### Stars

436 stars

### Watchers

11 watching

### Forks

[33 forks](https://github.com/badkeys/badkeys/forks)

[Report repository](https://github.com/contact/report-content?content_url=https%3A%2F%2Fgithub.com%2Fbadkeys%2Fbadkeys&report=badkeys+%28user%29)

## Releases

## Packages

## Used by

## Contributors

## Languages
