---
url: "https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html"
title: "dh_installsystemduser(1) — debhelper — Debian bookworm — Debian Manpages"
captured: "2026-11-19T22:29:43Z"
via: "live"
sha256: "7d70008143f91828c25d64d8258b275277ebe25be87cbec3dd3cb32587d3c7f8"
cited_in:
---

# dh_installsystemduser(1) — debhelper — Debian bookworm — Debian Manpages

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html>

https://www.debian.org/

[MANPAGES](https://manpages.debian.org/)

[Skip Quicknav](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#content)

- [Index](https://manpages.debian.org/)
- [About Manpages](https://manpages.debian.org/about.html)
- [FAQ](https://manpages.debian.org/faq.html)
- [Service Information](https://wiki.debian.org/manpages.debian.org)

/ [bookworm](https://manpages.debian.org/contents-bookworm.html) / [debhelper](https://manpages.debian.org/bookworm/debhelper/index.html) / dh_installsystemduser(1)

links

-  [language-indep link](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1)
-  [package tracker](https://tracker.debian.org/pkg/debhelper)
-  [raw man page](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.gz)

table of contents

-  [NAME](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#NAME)
-  [SYNOPSIS](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#SYNOPSIS)
-  [DESCRIPTION](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#DESCRIPTION)
-  [FILES](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#FILES)
-  [OPTIONS](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#OPTIONS)
-  [NOTES](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#NOTES)
-  [SEE ALSO](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#SEE_ALSO)
-  [AUTHORS](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#AUTHORS)

other versions

-  [bookworm](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html) 13.11.4
-  [bookworm-backports](https://manpages.debian.org/bookworm-backports/debhelper/dh_installsystemduser.1.en.html) 13.23~bpo12+1
-  [testing](https://manpages.debian.org/testing/debhelper/dh_installsystemduser.1.en.html) 13.24.2
-  [unstable](https://manpages.debian.org/unstable/debhelper/dh_installsystemduser.1.en.html) 13.24.2

[Scroll to navigation](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#panels)

| DH_INSTALLSYSTEMDUSER(1)  | Debhelper  | DH_INSTALLSYSTEMDUSER(1)

# NAME[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#NAME)

dh_installsystemduser - install systemd unit files

# SYNOPSIS[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#SYNOPSIS)

dh_installsystemduser [debhelper options] [--no-enable] [--name=name] [unit file ...]

# DESCRIPTION[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#DESCRIPTION)

dh_installsystemduser finds the systemd user instance service files installed by a package and generates preinst, postinst, and prerm code blocks for enabling, disabling, starting, stopping, and restarting the corresponding systemd user instance services, when the package is installed, updated, or removed. These snippets are added to the maintainer scripts by [dh_installdeb(1)](https://manpages.debian.org/bookworm/debhelper/dh_installdeb.1.en.html).

[deb-systemd-helper(1)](https://manpages.debian.org/bookworm/init-system-helpers/deb-systemd-helper.1p.en.html) is used to enable and disable the systemd units, thus it is not necessary that the machine actually runs systemd during package installation time, enabling happens on all machines.

dh_installsystemduser operates on all user instance unit files installed by a package. For only generating blocks for specific unit files, pass them as arguments. Specific unit files can be excluded from processing using the -X common debhelper(1) option.

# FILES[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#FILES)

[debian/package.user.path, debian/package@.user.path, debian/package.user.service, debian/package@.user.service, debian/package.user.socket, debian/package@.user.socket, debian/package.user.target, debian/package@.user.target, debian/package.user.timer, debian/package@.user.timer](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#debian/)

If any of those files exists, they are installed into usr/lib/systemd/user/ in the package build directory removing the .user file name part.

# OPTIONS[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#OPTIONS)

[--name=name](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#name=)

Install the service file as name.service instead of the default filename package.service. When this parameter is used, dh_installsystemd looks for and installs files named debian/package.name.user.service instead of the usual debian/package.user.service. Moreover, maintainer scripts are only generated for units that match the given name.

[--no-enable](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#no)

Disable the service(s) on purge, but do not enable them on install.

# NOTES[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#NOTES)

This command is not idempotent. [dh_prep(1)](https://manpages.debian.org/bookworm/debhelper/dh_prep.1.en.html) should be called between invocations of this command (with the same arguments). Otherwise, it may cause multiple instances of the same text to be added to maintainer scripts.

# SEE ALSO[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#SEE_ALSO)

[debhelper(7)](https://manpages.debian.org/bookworm/debhelper/debhelper.7.en.html), [dh_installsystemd(1)](https://manpages.debian.org/bookworm/debhelper/dh_installsystemd.1.en.html), [deb-systemd-helper(1)](https://manpages.debian.org/bookworm/init-system-helpers/deb-systemd-helper.1p.en.html)

# AUTHORS[¶](https://manpages.debian.org/bookworm/debhelper/dh_installsystemduser.1.en.html#AUTHORS)

pkg-systemd-maintainers@lists.alioth.debian.org

| 2023-01-02  | 13.11.4

|  Source file:   |  dh_installsystemduser.1.en.gz (from [debhelper 13.11.4](http://snapshot.debian.org/package/debhelper/13.11.4/))

|  Source last updated:   |  2023-01-02T14:54:26Z

|  Converted to HTML:   |  2025-04-24T06:35:07Z

debiman HEAD, see [github.com/Debian/debiman](https://github.com/Debian/debiman/). Found a problem? See the [FAQ](https://manpages.debian.org/faq.html).
