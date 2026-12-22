---
url: "https://pip.pypa.io/en/stable/user_guide/"
title: "User Guide - pip documentation v26.3.1ContentsMenuExpandLight modeDark modeAuto light/dark, in light modeAuto light/dark, in dark mode"
captured: "2026-12-22T20:21:42Z"
via: "live"
sha256: "52f5faff30b7f468ed6167343bfb595f7ddc533f0b1244c93dbc85080c0d8e85"
wayback: "https://web.archive.org/web/20261219010218/https://pip.pypa.io/en/stable/user_guide/"
cited_in:
  - "docs/research/hardening.md"
---

# User Guide - pip documentation v26.3.1ContentsMenuExpandLight modeDark modeAuto light/dark, in light modeAuto light/dark, in dark mode

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://pip.pypa.io/en/stable/user_guide/>
> Snapshot: <https://web.archive.org/web/20261219010218/https://pip.pypa.io/en/stable/user_guide/>

# User Guide[¶](https://pip.pypa.io/en/stable/user_guide/#user-guide)

## Running pip[¶](https://pip.pypa.io/en/stable/user_guide/#running-pip)

Pip is a command line program. When you install pip, a pip command is added to your system, which can be run from the command prompt as follows:

Unix/macOS

```
python -m pip <pip arguments>

```

python -m pip executes pip using the Python interpreter you specified as python. So /usr/bin/python3.7 -m pip means you are executing pip for your interpreter located at /usr/bin/python3.7.

Windows

```
py -m pip <pip arguments>

```

py -m pip executes pip using the latest Python interpreter you have installed. For more details, read the [Python Windows launcher](https://docs.python.org/3/using/windows.html#launcher) docs.

## Installing Packages[¶](https://pip.pypa.io/en/stable/user_guide/#installing-packages)

Pip supports installing from [PyPI](https://pypi.org/), version control, local projects, and directly from distribution files.

The most common scenario is to install from [PyPI](https://pypi.org/) using [Requirement Specifiers](https://pip.pypa.io/en/stable/reference/requirement-specifiers/#requirement-specifiers)

Unix/macOS

```
python -m pip install SomePackage            # latest version
python -m pip install SomePackage==1.0.4     # specific version
python -m pip install 'SomePackage>=1.0.4'     # minimum version

```

Windows

```
py -m pip install SomePackage            # latest version
py -m pip install SomePackage==1.0.4     # specific version
py -m pip install 'SomePackage>=1.0.4'   # minimum version

```

For more information and examples, see the [pip install](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install) reference.

Basic Authentication Credentials

This is now covered in [Authentication](https://pip.pypa.io/en/stable/topics/authentication/).

netrc Support

This is now covered in [Authentication](https://pip.pypa.io/en/stable/topics/authentication/).

Keyring Support

This is now covered in [Authentication](https://pip.pypa.io/en/stable/topics/authentication/).

## Using a Proxy Server[¶](https://pip.pypa.io/en/stable/user_guide/#using-a-proxy-server)

When installing packages from [PyPI](https://pypi.org/), pip requires internet access, which in many corporate environments requires an outbound HTTP proxy server.

Pip can be configured to connect through a proxy server in various ways:

-

using the --proxy command-line option to specify a proxy in the form scheme://[user:passwd@]proxy.server:port

-

using proxy in a [Configuration Files](https://pip.pypa.io/en/stable/topics/configuration/#config-file)

-

by setting the standard environment-variables http_proxy, https_proxy and no_proxy.

-

using the --no-proxy-env command-line option to ignore proxies set through those environment variables (an explicit --proxy is still used).

-

using the environment variable PIP_USER_AGENT_USER_DATA to include a JSON-encoded string in the user-agent variable used in pip’s requests.

## Requirements Files[¶](https://pip.pypa.io/en/stable/user_guide/#requirements-files)

“Requirements files” are files containing a list of items to be installed using [pip install](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install) like so:

Unix/macOS

```
python -m pip install -r requirements.txt

```

Windows

```
py -m pip install -r requirements.txt

```

Details on the format of the files are here: [Requirements File Format](https://pip.pypa.io/en/stable/reference/requirements-file-format/#requirements-file-format).

Logically, a Requirements file is just a list of [pip install](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install) arguments placed in a file. Note that you should not rely on the items in the file being installed by pip in any particular order.

Requirements files can also be served via a URL, e.g. http://example.com/requirements.txt besides as local files, so that they can be stored and served in a centralized place.

In practice, there are 4 common uses of Requirements files:

-

Requirements files are used to hold the result from [pip freeze](https://pip.pypa.io/en/stable/cli/pip_freeze/#pip-freeze) for the purpose of achieving [Repeatable Installs](https://pip.pypa.io/en/stable/topics/repeatable-installs/). In this case, your requirement file contains a pinned version of everything that was installed when pip freeze was run.

Unix/macOS

```
python -m pip freeze > requirements.txt
python -m pip install -r requirements.txt

```

Windows

```
py -m pip freeze > requirements.txt
py -m pip install -r requirements.txt

```

-

Requirements files are used to force pip to properly resolve dependencies. pip 20.2 and earlier [doesn’t have true dependency resolution](https://github.com/pypa/pip/issues/988), but instead simply uses the first specification it finds for a project. E.g. if pkg1 requires pkg3>=1.0 and pkg2 requires pkg3>=1.0,<=2.0, and if pkg1 is resolved first, pip will only use pkg3>=1.0, and could easily end up installing a version of pkg3 that conflicts with the needs of pkg2. To solve this problem, you can place pkg3>=1.0,<=2.0 (i.e. the correct specification) into your requirements file directly along with the other top level requirements. Like so:

```
pkg1
pkg2
pkg3>=1.0,<=2.0

```

-

Requirements files are used to force pip to install an alternate version of a sub-dependency. For example, suppose ProjectA in your requirements file requires ProjectB, but the latest version (v1.3) has a bug, you can force pip to accept earlier versions like so:

```
ProjectA
ProjectB<1.3

```

-

Requirements files are used to override a dependency with a local patch that lives in version control. For example, suppose a dependency SomeDependency from PyPI has a bug, and you can’t wait for an upstream fix. You could clone/copy the src, make the fix, and place it in VCS with the tag sometag. You’d reference it in your requirements file with a line like so:

```
SomeDependency @ git+https://myvcs.com/some_dependency@sometag

```

If SomeDependency was previously a top-level requirement in your requirements file, then replace that line with the new line. If SomeDependency is a sub-dependency, then add the new line.

It’s important to be clear that pip determines package dependencies using the project metadata (typically in pyproject.toml or setup.py), not by discovering requirements.txt files embedded in projects.

See also:

-

[Requirements File Format](https://pip.pypa.io/en/stable/reference/requirements-file-format/#requirements-file-format)

-

[pip freeze](https://pip.pypa.io/en/stable/cli/pip_freeze/#pip-freeze)

-

[“setup.py vs requirements.txt” (an article by Donald Stufft)](https://caremad.io/2013/07/setup-vs-requirement/)

## Constraints Files[¶](https://pip.pypa.io/en/stable/user_guide/#constraints-files)

Constraints files are requirements files that only control which version of a requirement is installed, not whether it is installed or not. Their syntax and contents is a subset of [Requirements Files](https://pip.pypa.io/en/stable/user_guide/#requirements-files), with several kinds of syntax not allowed: constraints must have a name, they cannot be editable, and they cannot specify extras. In terms of semantics, there is one key difference: Including a package in a constraints file does not trigger installation of the package.

Use a constraints file like so:

Unix/macOS

```
python -m pip install -c constraints.txt

```

Windows

```
py -m pip install -c constraints.txt

```

Constraints files are used for exactly the same reason as requirements files when you don’t know exactly what things you want to install. For instance, say that the “helloworld” package doesn’t work in your environment, so you have a local patched version. Some things you install depend on “helloworld”, and some don’t.

One way to ensure that the patched version is used consistently is to manually audit the dependencies of everything you install, and if “helloworld” is present, write a requirements file to use when installing that thing.

Constraints files offer a better way: write a single constraints file for your organisation and use that everywhere. If the thing being installed requires “helloworld” to be installed, your fixed version specified in your constraints file will be used.

Constraints file support was added in pip 7.1. In [Changes to the pip dependency resolver in 20.3 (2020)](https://pip.pypa.io/en/stable/user_guide/#resolver-changes-2020) we did a fairly comprehensive overhaul, removing several undocumented and unsupported quirks from the previous implementation, and stripped constraints files down to being purely a way to specify global (version) limits for packages.

Same as requirements files, constraints files can also be served via a URL, e.g. http://example.com/constraints.txt, so that your organization can store and serve them in a centralized place.

### Build Constraints[¶](https://pip.pypa.io/en/stable/user_guide/#build-constraints)

Added in version 25.3.

Changed in version 26.2: Constraints files, including those set with the PIP_CONSTRAINT environment variable, no longer affect isolated build environments. Use build constraints to constrain build dependencies.

Build constraints are a type of constraints file that applies only to isolated build environments used for building packages from source. Unlike regular constraints, which affect the packages installed in your environment, build constraints only influence the versions of packages available during the build process.

This is useful when you need to constrain build dependencies (such as setuptools, cython, etc.) without affecting the final installed environment.

Use build constraints like so:

Unix/macOS

```
python -m pip install --build-constraint build-constraints.txt SomePackage

```

Windows

```
py -m pip install --build-constraint build-constraints.txt SomePackage

```

Example build constraints file (build-constraints.txt):

```
# Constrain setuptools version during build
setuptools>=45,<80
# Pin Cython for packages that use it to build
cython==0.29.24

```

The --build-constraint option can be set with the PIP_BUILD_CONSTRAINT environment variable.

## Controlling Pre-release Installation[¶](https://pip.pypa.io/en/stable/user_guide/#controlling-pre-release-installation)

Added in version 26.0.

By default, pip installs stable versions of packages, unless their specifier includes a pre-release version (e.g., SomePackage>=1.0a1) or if there are no stable versions available that satisfy the requirement. The --all-releases and --only-final options provide per-package control over pre-release selection.

Use --all-releases to allow pre-releases for specific packages:

Unix/macOS

```
python -m pip install --all-releases=DependencyPackage SomePackage
python -m pip install --all-releases=:all: SomePackage

```

Windows

```
py -m pip install --all-releases=DependencyPackage SomePackage
py -m pip install --all-releases=:all: SomePackage

```

Use --only-final to explicitly disable pre-releases for specific packages:

Unix/macOS

```
python -m pip install --only-final=DependencyPackage SomePackage
python -m pip install --only-final=:all: SomePackage

```

Windows

```
py -m pip install --only-final=DependencyPackage SomePackage
py -m pip install --only-final=:all: SomePackage

```

Both options accept :all: to apply to all packages, :none: to clear the setting, or comma-separated package names. Package-specific settings override :all:. These options can also be used in requirements files.

Note

The --pre flag is equivalent to --all-releases :all: but cannot be combined with --all-releases or --only-final.

## Filtering by Upload Time[¶](https://pip.pypa.io/en/stable/user_guide/#filtering-by-upload-time)

Added in version 26.0.

The --uploaded-prior-to option allows you to filter packages by their upload time to an index, only considering packages that were uploaded before a specified value. This can be useful for creating reproducible builds by ensuring you only install packages that were available at a known point in time.

Unix/macOS

```
python -m pip install --uploaded-prior-to=2025-03-16T00:00:00Z SomePackage
python -m pip install --uploaded-prior-to=P3D SomePackage

```

Windows

```
py -m pip install --uploaded-prior-to=2025-03-16T00:00:00Z SomePackage
py -m pip install --uploaded-prior-to=P3D SomePackage

```

The option accepts ISO 8601 datetime strings in several formats:

-

2025-03-16 - Date in local timezone

-

2025-03-16T12:30:00 - Datetime in local timezone

-

2025-03-16T12:30:00Z - Datetime in UTC

-

2025-03-16T12:30:00+05:00 - Datetime in UTC offset

For consistency across machines, use either UTC format (with ‘Z’ suffix) or UTC offset format (with timezone offset like ‘+05:00’). Local timezone formats may produce different results on different machines.

Changed in version 26.1.

--uploaded-prior-to also accepts a duration in the PnD format, where n is the number of days. This only considers packages uploaded at least n days ago. A day is always 24 hours; daylight savings and other time zone transitions are ignored.

-

P3D - uploaded at least 3 days ago

-

P7D - uploaded at least 7 days ago

-

P30D - uploaded at least 30 days ago

To override a duration set in configuration, pass P0D on the command line.

Warning

While a duration can help protect against supply chain attacks by avoiding newly published packages, it will also delay security fixes reaching your environment. If you use this option, pair it with a vulnerability scanning tool such as Dependabot or pip-audit so that you are notified of security issues independently of your update schedule.

Note

This option only applies to packages from remote indexes, not local files or VCS requirements. Local package files are allowed regardless of the --uploaded-prior-to setting, e.g. pip install /path/to/package.whl, packages from --find-links directories, or VCS requirements like git+https://....

This option requires package indexes that provide upload-time metadata (such as PyPI). If the index does not provide upload-time metadata for a package file, pip will fail immediately with an error message indicating that upload-time metadata is required when using --uploaded-prior-to.

You can combine this option with other filtering mechanisms like constraints files:

Unix/macOS

```
python -m pip install -c constraints.txt --uploaded-prior-to=2025-03-16 SomePackage

```

Windows

```
py -m pip install -c constraints.txt --uploaded-prior-to=2025-03-16 SomePackage

```

## Refreshing Package Metadata[¶](https://pip.pypa.io/en/stable/user_guide/#refreshing-package-metadata)

Added in version 26.2.

By default, pip may use cached package index information when looking for packages. If you have just published a new version of a package and want to install it immediately without waiting for the cache to expire, use --refresh-package:

Unix/macOS

```
python -m pip install --refresh-package=requests requests

```

Windows

```
py -m pip install --refresh-package=requests requests

```

The option accepts :all: to force refresh for all packages, :none: to disable refresh entirely, or a comma-separated list of package names to refresh only specific packages:

Unix/macOS

```
# Refresh metadata for a single package
python -m pip install --refresh-package=requests requests

# Refresh metadata for multiple packages
python -m pip install --refresh-package=requests,urllib3 requests urllib3

# Refresh metadata for all packages
python -m pip install --refresh-package=:all: -r requirements.txt

# Disable refresh explicitly
python -m pip install --refresh-package=:none: -r requirements.txt

```

Windows

```
py -m pip install --refresh-package=requests requests
py -m pip install --refresh-package=requests,urllib3 requests urllib3
py -m pip install --refresh-package=:all: -r requirements.txt
py -m pip install --refresh-package=:none: -r requirements.txt

```

## Dependency Groups[¶](https://pip.pypa.io/en/stable/user_guide/#dependency-groups)

Added in version 25.1.

“Dependency Groups” are lists of items to be installed stored in a pyproject.toml file.

A dependency group is logically just a list of requirements, similar to the contents of [Requirements Files](https://pip.pypa.io/en/stable/user_guide/#requirements-files). Unlike requirements files, dependency groups cannot contain non-package arguments for [pip install](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install).

Groups can be declared like so:

```
# pyproject.toml
[dependency-groups]
groupA = [
    "pkg1",
    "pkg2",
]

```

and installed with [pip install](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install) like so:

Unix/macOS

```
python -m pip install --group groupA

```

Windows

```
py -m pip install --group groupA

```

Full details on the contents of [dependency-groups] and more examples are available in [the specification documentation](https://packaging.python.org/en/latest/specifications/dependency-groups/#dependency-groups).

Note

Dependency Groups are defined by a standard, and therefore do not support pip-specific syntax for requirements, only [standard dependency specifiers](https://packaging.python.org/en/latest/specifications/dependency-specifiers/#dependency-specifiers).

Pip does not search projects or directories to discover pyproject.toml files. The --group option is used to pass the path to the file, and if the path is omitted, as in the example above, it defaults to pyproject.toml in the current directory. Using explicit paths, [pip install](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install) can use a file from another directory. For example:

Unix/macOS

```
python -m pip install --group './project/subproject/pyproject.toml:groupA'

```

Windows

```
py -m pip install --group './project/subproject/pyproject.toml:groupA'

```

This also makes it possible to install groups from multiple different projects at once. For example, with a directory structure like so:

```
+ project/
  + sub1/
    - pyproject.toml
  + sub2/
    - pyproject.toml

```

it is possible to install, from the project/ directory, groups from the subprojects thusly:

Unix/macOS

```
python -m pip install --group './sub1/pyproject.toml:groupA' --group './sub2/pyproject.toml:groupB'

```

Windows

```
py -m pip install --group './sub1/pyproject.toml:groupA' --group './sub2/pyproject.toml:groupB'

```

### Non-default groups in lock files[¶](https://pip.pypa.io/en/stable/user_guide/#non-default-groups-in-lock-files)

By default, -r pylock.toml installs the lock file’s default groups. To select non-default groups instead, pass the local lock file’s path and each group name to --group:

Unix/macOS

```
python -m pip install --group pylock.toml:dev --group pylock.toml:docs

```

Windows

```
py -m pip install --group pylock.toml:dev --group pylock.toml:docs

```

Add -r pylock.toml to either command to include the default groups as well. Lock entries without markers are included in both cases. Named lock files such as pylock.tests.toml are also supported.

Extras can be selected with --group "pylock.toml[extra]:dev". Repeated references to the same lock file combine their extras and groups before evaluating package markers.

## Installing only dependencies[¶](https://pip.pypa.io/en/stable/user_guide/#installing-only-dependencies)

Added in version 26.2.

In some cases it is desirable to install only the dependencies of a package, not the package itself. This is possible with the --only-deps flag, which instructs pip to handle only the dependencies of the supplied packages. Consider the package SomePackage with the dependency SomeDependency. To install SomeDependency but not SomePackage:

Unix/macOS

```
python -m pip install SomePackage --only-deps

```

Windows

```
py -m pip install SomePackage --only-deps

```

Note that --only-deps is incompatible with the legacy resolver (--use-deprecated=legacy-resolver), dependency groups (--group), -r/ --requirement, --requirements-from-script, and --no-deps.

In some situations, --only-deps can exhibit seemingly confusing behavior. Consider the example above: SomePackage which depends on SomeDependency. If you specify both with --only-deps, pip will not install SomeDependency, as both dependencies are user-supplied:

Unix/macOS

```
python -m pip install SomePackage SomeDependency --only-deps

```

Windows

```
py -m pip install SomePackage SomeDependency --only-deps

```

The reason is that it is impossible to know what the intent of the user is, as pip cannot guess if the user wants to install SomeDependency as a dependency of SomePackage or if they do not want to install it. To keep the implementation easy and err on the side of caution, pip will thus not install SomeDependency.

### A note on --only-deps and --requirement / --requirements-from-script and --group[¶](https://pip.pypa.io/en/stable/user_guide/#a-note-on-only-deps-and-requirement-requirements-from-script-and-group)

The --only-deps option is inherently incompatible with --requirement and --group.

In the --requirements case, all specified packages are considered to be user-supplied; thus when pip would allow both options together, no packages listed in the requirements file would be installed, but all dependencies not listed would be. The same applies for --requirements-from-script.

Similarly, the --group option already allows to install only a set of dependencies meant for a specific purpose, e.g., for building the documentation or setting up a developer environment. Pip considers the members of the group to be user-supplied. Pairing this with --only-deps would make it impossible to know if the user wanted to install the dependencies of the packages listed in the group, or if they were expecting the packages of the group to be installed.

## Installing from Wheels[¶](https://pip.pypa.io/en/stable/user_guide/#id6)

“Wheel” is a built, archive format that can greatly speed installation compared to building and installing from source archives. For more information, see the [specification](https://packaging.python.org/en/latest/specifications/binary-distribution-format/#binary-distribution-format).

Pip prefers wheels where they are available. To disable this, use the [--no-binary](https://pip.pypa.io/en/stable/cli/pip_install/#install-no-binary) flag for [pip install](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install).

If no satisfactory wheels are found, pip will default to finding source archives.

To install directly from a wheel archive:

Unix/macOS

```
python -m pip install SomePackage-1.0-py2.py3-none-any.whl

```

Windows

```
py -m pip install SomePackage-1.0-py2.py3-none-any.whl

```

To include optional dependencies provided in the provides_extras metadata in the wheel, you must add quotes around the install target name:

Unix/macOS

```
python -m pip install './somepackage-1.0-py2.py3-none-any.whl[my-extras]'

```

Windows

```
py -m pip install './somepackage-1.0-py2.py3-none-any.whl[my-extras]'

```

Note

In the future, the path[extras] syntax may become deprecated. It is recommended to use [standard](https://packaging.python.org/en/latest/specifications/dependency-specifiers/#dependency-specifiers) syntax wherever possible.

For the cases where wheels are not available, pip offers [pip wheel](https://pip.pypa.io/en/stable/cli/pip_wheel/#pip-wheel) as a convenience, to build wheels for all your requirements and dependencies.

To build wheels for your requirements and all their dependencies to a local directory:

Unix/macOS

```
python -m pip install wheel
python -m pip wheel --wheel-dir=/local/wheels -r requirements.txt

```

Windows

```
py -m pip install wheel
py -m pip wheel --wheel-dir=/local/wheels -r requirements.txt

```

And then to install those requirements just using your local directory of wheels (and not from PyPI):

Unix/macOS

```
python -m pip install --no-index --find-links=/local/wheels -r requirements.txt

```

Windows

```
py -m pip install --no-index --find-links=/local/wheels -r requirements.txt

```

## Uninstalling Packages[¶](https://pip.pypa.io/en/stable/user_guide/#uninstalling-packages)

Pip is able to uninstall most packages like so:

Unix/macOS

```
python -m pip uninstall SomePackage

```

Windows

```
py -m pip uninstall SomePackage

```

Pip also performs an automatic uninstall of an old version of a package before upgrading to a newer version.

For more information and examples, see the [pip uninstall](https://pip.pypa.io/en/stable/cli/pip_uninstall/#pip-uninstall) reference.

## Listing Packages[¶](https://pip.pypa.io/en/stable/user_guide/#listing-packages)

To list installed packages:

Unix/macOS

```
$ python -m pip list
docutils (0.9.1)
Jinja2 (2.6)
Pygments (1.5)
Sphinx (1.1.2)

```

Windows

```
C:\> py -m pip list
docutils (0.9.1)
Jinja2 (2.6)
Pygments (1.5)
Sphinx (1.1.2)

```

To list outdated packages, and show the latest version available:

Unix/macOS

```
$ python -m pip list --outdated
docutils (Current: 0.9.1 Latest: 0.10)
Sphinx (Current: 1.1.2 Latest: 1.1.3)

```

Windows

```
C:\> py -m pip list --outdated
docutils (Current: 0.9.1 Latest: 0.10)
Sphinx (Current: 1.1.2 Latest: 1.1.3)

```

To show details about an installed package:

Unix/macOS

```
$ python -m pip show sphinx
---
Name: Sphinx
Version: 1.1.3
Location: /my/env/lib/pythonx.x/site-packages
Requires: Pygments, Jinja2, docutils

```

Windows

```
C:\> py -m pip show sphinx
---
Name: Sphinx
Version: 1.1.3
Location: /my/env/lib/pythonx.x/site-packages
Requires: Pygments, Jinja2, docutils

```

For more information and examples, see the [pip list](https://pip.pypa.io/en/stable/cli/pip_list/#pip-list) and [pip show](https://pip.pypa.io/en/stable/cli/pip_show/#pip-show) reference pages.

## Searching for Packages[¶](https://pip.pypa.io/en/stable/user_guide/#searching-for-packages)

Pip can search remote indexes that provide an XML-RPC search API for packages using the pip search command:

Unix/macOS

```
python -m pip search "query"

```

Windows

```
py -m pip search "query"

```

The query will be used to search the names and summaries of all packages.

Note

[PyPI](https://pypi.org/) has removed its XML-RPC search API, so pip search no longer works against PyPI. To search for packages on PyPI, use the [PyPI search page](https://pypi.org/search/) in a browser instead.

For more information and examples, see the [pip search](https://pip.pypa.io/en/stable/cli/pip_search/#pip-search) reference.

Configuration

This is now covered in [Configuration](https://pip.pypa.io/en/stable/topics/configuration/).

Config file

This is now covered in [Configuration](https://pip.pypa.io/en/stable/topics/configuration/).

Environment Variables

This is now covered in [Configuration](https://pip.pypa.io/en/stable/topics/configuration/).

Config Precedence

This is now covered in [Configuration](https://pip.pypa.io/en/stable/topics/configuration/).

## Command Completion[¶](https://pip.pypa.io/en/stable/user_guide/#command-completion)

Pip comes with support for command line completion in bash, zsh and fish.

To setup for bash:

```
python -m pip completion --bash >> ~/.profile

```

To setup for zsh:

```
python -m pip completion --zsh >> ~/.zshrc

```

If you see command not found: compdef, ensure your ~/.zshrc initializes auto-completion (for example, by running autoload -Uz compinit && compinit) before the appended pip snippet.

To setup for fish:

```
python -m pip completion --fish > ~/.config/fish/completions/pip.fish

```

To setup for powershell:

```
python -m pip completion --powershell | Out-File -Encoding default -Append $PROFILE

```

Alternatively, you can use the result of the completion command directly with the eval function of your shell, e.g. by adding the following to your startup file:

```
eval "`pip completion --bash`"

```

## Installing from local packages[¶](https://pip.pypa.io/en/stable/user_guide/#installing-from-local-packages)

In some cases, you may want to install from local packages only, with no traffic to PyPI.

First, download the archives that fulfill your requirements:

Unix/macOS

```
python -m pip download --destination-directory DIR -r requirements.txt

```

Windows

```
py -m pip download --destination-directory DIR -r requirements.txt

```

Note that pip download will look in your wheel cache first, before trying to download from PyPI. If you’ve never installed your requirements before, you won’t have a wheel cache for those items. In that case, if some of your requirements don’t come as wheels from PyPI, and you want wheels, then run this instead:

Unix/macOS

```
python -m pip wheel --wheel-dir DIR -r requirements.txt

```

Windows

```
py -m pip wheel --wheel-dir DIR -r requirements.txt

```

Then, to install from local only, you’ll be using [--find-links](https://pip.pypa.io/en/stable/cli/pip_install/#install-find-links) and [--no-index](https://pip.pypa.io/en/stable/cli/pip_install/#install-no-index) like so:

Unix/macOS

```
python -m pip install --no-index --find-links=DIR -r requirements.txt

```

Windows

```
py -m pip install --no-index --find-links=DIR -r requirements.txt

```

## “Only if needed” Recursive Upgrade[¶](https://pip.pypa.io/en/stable/user_guide/#only-if-needed-recursive-upgrade)

pip install --upgrade now has a --upgrade-strategy option which controls how pip handles upgrading of dependencies. There are 2 upgrade strategies supported:

-

eager: upgrades all dependencies regardless of whether they still satisfy the new parent requirements

-

only-if-needed: upgrades a dependency only if it does not satisfy the new parent requirements

The default strategy is only-if-needed. This was changed in pip 10.0 due to the breaking nature of eager when upgrading conflicting dependencies.

It is important to note that --upgrade affects direct requirements (e.g. those specified on the command-line or via a requirements file) while --upgrade-strategy affects indirect requirements (dependencies of direct requirements).

As an example, say SomePackage has a dependency, SomeDependency, and both of them are already installed but are not the latest available versions:

-

pip install SomePackage: will not upgrade the existing SomePackage or SomeDependency.

-

pip install --upgrade SomePackage: will upgrade SomePackage, but not SomeDependency (unless a minimum requirement is not met).

-

pip install --upgrade SomePackage --upgrade-strategy=eager: upgrades both SomePackage and SomeDependency.

As an historic note, an earlier “fix” for getting the only-if-needed behaviour was:

Unix/macOS

```
python -m pip install --upgrade --no-deps SomePackage
python -m pip install SomePackage

```

Windows

```
py -m pip install --upgrade --no-deps SomePackage
py -m pip install SomePackage

```

A proposal for an upgrade-all command is being considered as a safer alternative to the behaviour of eager upgrading.

## User Installs[¶](https://pip.pypa.io/en/stable/user_guide/#user-installs)

With Python 2.6 came the [“user scheme” for installation](https://docs.python.org/3/library/sysconfig.html#sysconfig-user-scheme), which means that all Python distributions support an alternative install location that is specific to a user. The default location for each OS is explained in the python documentation for the [site.USER_BASE](https://docs.python.org/3/library/site.html#site.USER_BASE) variable. This mode of installation can be turned on by specifying the [--user](https://pip.pypa.io/en/stable/cli/pip_install/#install-user) option to pip install.

Moreover, the “user scheme” can be customized by setting the PYTHONUSERBASE environment variable, which updates the value of site.USER_BASE.

To install “SomePackage” into an environment with site.USER_BASE customized to ‘/myappenv’, do the following:

Unix/macOS

```
export PYTHONUSERBASE=/myappenv
python -m pip install --user SomePackage

```

Windows

```
set PYTHONUSERBASE=c:/myappenv
py -m pip install --user SomePackage

```

pip install --user follows four rules:

-

When globally installed packages are on the python path, and they conflict with the installation requirements, they are ignored, and not uninstalled.

-

When globally installed packages are on the python path, and they satisfy the installation requirements, pip does nothing, and reports that requirement is satisfied (similar to how global packages can satisfy requirements when installing packages in a --system-site-packages virtualenv).

-

Pip will not perform a --user install in a --no-site-packages virtualenv (i.e. the default kind of virtualenv), due to the user site not being on the python path. The installation would be pointless.

-

In a --system-site-packages virtualenv, pip will not install a package that conflicts with a package in the virtualenv site-packages. The --user installation would lack sys.path precedence and be pointless.

To make the rules clearer, here are some examples:

From within a --no-site-packages virtualenv (i.e. the default kind):

Unix/macOS

```
$ python -m pip install --user SomePackage
Can not perform a '--user' install. User site-packages are not visible in this virtualenv.

```

Windows

```
C:\> py -m pip install --user SomePackage
Can not perform a '--user' install. User site-packages are not visible in this virtualenv.

```

From within a --system-site-packages virtualenv where SomePackage==0.3 is already installed in the virtualenv:

Unix/macOS

```
$ python -m pip install --user SomePackage==0.4
Will not install to the user site because it will lack sys.path precedence

```

Windows

```
C:\> py -m pip install --user SomePackage==0.4
Will not install to the user site because it will lack sys.path precedence

```

From within a real python, where SomePackage is not installed globally:

Unix/macOS

```
$ python -m pip install --user SomePackage
[...]
Successfully installed SomePackage

```

Windows

```
C:\> py -m pip install --user SomePackage
[...]
Successfully installed SomePackage

```

From within a real python, where SomePackage is installed globally, but is not the latest version:

Unix/macOS

```
$ python -m pip install --user SomePackage
[...]
Requirement already satisfied (use --upgrade to upgrade)
$ python -m pip install --user --upgrade SomePackage
[...]
Successfully installed SomePackage

```

Windows

```
C:\> py -m pip install --user SomePackage
[...]
Requirement already satisfied (use --upgrade to upgrade)
C:\> py -m pip install --user --upgrade SomePackage
[...]
Successfully installed SomePackage

```

From within a real python, where SomePackage is installed globally, and is the latest version:

Unix/macOS

```
$ python -m pip install --user SomePackage
[...]
Requirement already satisfied (use --upgrade to upgrade)
$ python -m pip install --user --upgrade SomePackage
[...]
Requirement already up-to-date: SomePackage
# force the install
$ python -m pip install --user --ignore-installed SomePackage
[...]
Successfully installed SomePackage

```

Windows

```
C:\> py -m pip install --user SomePackage
[...]
Requirement already satisfied (use --upgrade to upgrade)
C:\> py -m pip install --user --upgrade SomePackage
[...]
Requirement already up-to-date: SomePackage
# force the install
C:\> py -m pip install --user --ignore-installed SomePackage
[...]
Successfully installed SomePackage

```

Ensuring Repeatability

This is now covered in [Repeatable Installs](https://pip.pypa.io/en/stable/topics/repeatable-installs/).

Fixing conflicting dependencies

This is now covered in [Dependency Resolution](https://pip.pypa.io/en/stable/topics/dependency-resolution/).

## Using pip from your program[¶](https://pip.pypa.io/en/stable/user_guide/#using-pip-from-your-program)

As noted previously, pip is a command line program. While it is implemented in Python, and so is available from your Python code via import pip, you must not use pip’s internal APIs in this way. There are a number of reasons for this:

-

The pip code assumes that it is in sole control of the global state of the program. pip manages things like the logging system configuration, or the values of the standard IO streams, without considering the possibility that user code might be affected.

-

Pip’s code is not thread safe. If you were to run pip in a thread, there is no guarantee that either your code or pip’s would work as you expect.

-

Pip assumes that once it has finished its work, the process will terminate. It doesn’t need to handle the possibility that other code will continue to run after that point, so (for example) calling pip twice in the same process is likely to have issues.

This does not mean that the pip developers are opposed in principle to the idea that pip could be used as a library - it’s just that this isn’t how it was written, and it would be a lot of work to redesign the internals for use as a library, handling all of the above issues, and designing a usable, robust and stable API that we could guarantee would remain available across multiple releases of pip. And we simply don’t currently have the resources to even consider such a task.

What this means in practice is that everything inside of pip is considered an implementation detail. Even the fact that the import name is pip is subject to change without notice. While we do try not to break things as much as possible, all the internal APIs can change at any time, for any reason. It also means that we generally won’t fix issues that are a result of using pip in an unsupported way.

It should also be noted that installing packages into sys.path in a running Python process is something that should only be done with care. The import system caches certain data, and installing new packages while a program is running may not always behave as expected. In practice, there is rarely an issue, but it is something to be aware of.

Having said all of the above, it is worth covering the options available if you decide that you do want to run pip from within your program. The most reliable approach, and the one that is fully supported, is to run pip in a subprocess. This is easily done using the standard subprocess module:

```
subprocess.check_call([sys.executable, '-m', 'pip', 'install', 'my_package'])

```

If you want to process the output further, use one of the other APIs in the module. We are using [freeze](https://pip.pypa.io/en/latest/reference/pip_freeze/) here which outputs installed packages in requirements format.:

```
reqs = subprocess.check_output([sys.executable, '-m', 'pip', 'freeze'])

```

To programmatically monitor download progress use the --progress-bar=raw option. This will print lines to stdout in the format Progress CURRENT of TOTAL, where CURRENT and TOTAL are integers and the unit is bytes. If the real total is unknown then TOTAL is set to 0. Be aware that the specific formatting of pip’s outputs are not guaranteed to be the same in future versions.

If you don’t want to use pip’s command line functionality, but are rather trying to implement code that works with Python packages, their metadata, or PyPI, then you should consider other, supported, packages that offer this type of ability. Some examples that you could consider include:

-

packaging - Utilities to work with standard package metadata (versions, requirements, etc.)

-

importlib.metadata in the Python stdlib - Functions for querying what packages the user has installed on their system.

-

distlib - Packaging and distribution utilities (including functions for interacting with PyPI).

## Changes to the pip dependency resolver in 20.3 (2020)[¶](https://pip.pypa.io/en/stable/user_guide/#changes-to-the-pip-dependency-resolver-in-20-3-2020)

Pip 20.3 has a new dependency resolver, on by default for Python 3 users. (Pip 20.1 and 20.2 included pre-release versions of the new dependency resolver, hidden behind optional user flags.) Read below for a migration guide, how to invoke the legacy resolver, and the deprecation timeline. We also made a [two-minute video explanation](https://www.youtube.com/watch?v=B4GQCBBsuNU) you can watch.

We will continue to improve the pip dependency resolver in response to testers’ feedback. Please give us feedback through the [resolver testing survey](https://tools.simplysecure.org/survey/index.php?r=survey/index&sid=989272&lang=en).

### Watch out for[¶](https://pip.pypa.io/en/stable/user_guide/#watch-out-for)

The big change in this release is to the pip dependency resolver within pip.

Computers need to know the right order to install pieces of software (“to install x, you need to install y first”). So, when Python programmers share software as packages, they have to precisely describe those installation prerequisites, and pip needs to navigate tricky situations where it’s getting conflicting instructions. This new dependency resolver will make pip better at handling that tricky logic, and make pip easier for you to use and troubleshoot.

The most significant changes to the resolver are:

-

It will reduce inconsistency: it will no longer install a combination of packages that is mutually inconsistent. In older versions of pip, it is possible for pip to install a package which does not satisfy the declared requirements of another installed package. For example, in pip 20.0, pip install "six<1.12" "virtualenv==20.0.2" does the wrong thing, “successfully” installing six==1.11, even though virtualenv==20.0.2 requires six>=1.12.0,<2 ([defined here](https://github.com/pypa/virtualenv/blob/20.0.2/setup.cfg#L42-L50)). The new resolver, instead, outright rejects installing anything if it gets that input.

-

It will be stricter - if you ask pip to install two packages with incompatible requirements, it will refuse (rather than installing a broken combination, like it did in previous versions).

So, if you have been using workarounds to force pip to deal with incompatible or inconsistent requirements combinations, now’s a good time to fix the underlying problem in the packages, because pip will be stricter from here on out.

This also means that, when you run a pip install command, pip only considers the packages you are installing in that command, and may break already-installed packages. It will not guarantee that your environment will be consistent all the time. If you pip install x and then pip install y, it’s possible that the version of y you get will be different than it would be if you had run pip install x y in a single command. We are considering changing this behavior (per [#7744](https://github.com/pypa/pip/issues/7744)) and would like your thoughts on what pip’s behavior should be; please answer [our survey on upgrades that create conflicts](https://docs.google.com/forms/d/e/1FAIpQLSeBkbhuIlSofXqCyhi3kGkLmtrpPOEBwr6iJA6SzHdxWKfqdA/viewform).

We are also changing our support for [Constraints Files](https://pip.pypa.io/en/stable/user_guide/#constraints-files), editable installs, and related functionality. We did a fairly comprehensive overhaul and stripped constraints files down to being purely a way to specify global (version) limits for packages, and so some combinations that used to be allowed will now cause errors. Specifically:

-

Constraints don’t override the existing requirements; they simply constrain what versions are visible as input to the resolver (see [#9020](https://github.com/pypa/pip/issues/9020))

-

Providing an editable requirement (-e .) does not cause pip to ignore version specifiers or constraints (see [#8076](https://github.com/pypa/pip/issues/8076)), and if you have a conflict between a pinned requirement and a local directory then pip will indicate that it cannot find a version satisfying both (see [#8307](https://github.com/pypa/pip/issues/8307))

-

Hash-checking mode requires that all requirements are specified as a == match on a version and may not work well in combination with constraints (see [#9020](https://github.com/pypa/pip/issues/9020) and [#8792](https://github.com/pypa/pip/issues/8792))

-

If necessary to satisfy constraints, pip will happily reinstall packages, upgrading or downgrading, without needing any additional command-line options (see [#8115](https://github.com/pypa/pip/issues/8115) and [Options that control the installation process](https://pip.pypa.io/en/stable/development/architecture/upgrade-options/))

-

Unnamed requirements are not allowed as constraints (see [#6628](https://github.com/pypa/pip/issues/6628) and [#8210](https://github.com/pypa/pip/issues/8210))

-

Links are not allowed as constraints (see [#8253](https://github.com/pypa/pip/issues/8253))

-

Constraints cannot have extras (see [#6628](https://github.com/pypa/pip/issues/6628))

Per our [Python 2 Support](https://pip.pypa.io/en/stable/development/release-process/#python-2-support) policy, pip 20.3 users who are using Python 2 will use the legacy resolver by default. Python 2 users should upgrade to Python 3 as soon as possible, since in pip 21.0 in January 2021, pip dropped support for Python 2 altogether.

### How to upgrade and migrate[¶](https://pip.pypa.io/en/stable/user_guide/#how-to-upgrade-and-migrate)

-

Install pip 20.3 with python -m pip install --upgrade pip.

-

Validate your current environment by running pip check. This will report if you have any inconsistencies in your set of installed packages. Having a clean installation will make it much less likely that you will hit issues with the new resolver (and may address hidden problems in your current environment!). If you run pip check and run into stuff you can’t figure out, please [ask for help in our issue tracker or chat](https://pip.pypa.io/).

-

Test the new version of pip.

While we have tried to make sure that pip’s test suite covers as many cases as we can, we are very aware that there are people using pip with many different workflows and build processes, and we will not be able to cover all of those without your help.

-

If you use pip to install your software, try out the new resolver and let us know if it works for you with pip install. Try:

-

installing several packages simultaneously

-

re-creating an environment using a requirements.txt file

-

using pip install --force-reinstall to check whether it does what you think it should

-

using constraints files

-

the “Setups to test with special attention” and “Examples to try” below

-

If you have a build pipeline that depends on pip installing your dependencies for you, check that the new resolver does what you need.

-

Run your project’s CI (test suite, build process, etc.) using the new resolver, and let us know of any issues.

-

If you have encountered resolver issues with pip in the past, check whether the new resolver fixes them, and read [Dealing with dependency conflicts](https://pip.pypa.io/en/stable/topics/dependency-resolution/#fixing-conflicting-dependencies). Also, let us know if the new resolver has issues with any workarounds you put in to address the current resolver’s limitations. We’ll need to ensure that people can transition off such workarounds smoothly.

-

If you develop or support a tool that wraps pip or uses it to deliver part of your functionality, please test your integration with pip 20.3.

-

Troubleshoot and try these workarounds if necessary.

-

If pip is taking longer to install packages, read [Dependency resolution backtracking](https://pip.pypa.io/en/stable/topics/dependency-resolution/) for ways to reduce the time pip spends backtracking due to dependency conflicts.

-

If you don’t want pip to actually resolve dependencies, use the --no-deps option. This is useful when you have a set of package versions that work together in reality, even though their metadata says that they conflict. For guidance on a long-term fix, read [Dealing with dependency conflicts](https://pip.pypa.io/en/stable/topics/dependency-resolution/#fixing-conflicting-dependencies).

-

If you run into resolution errors and need a workaround while you’re fixing their root causes, you can choose the old resolver behavior using the flag --use-deprecated=legacy-resolver. This will work until we release pip 21.0 (see [Deprecation timeline](https://pip.pypa.io/en/stable/user_guide/#deprecation-timeline-for-2020-resolver-changes)).

-

Please report bugs through the [resolver testing survey](https://tools.simplysecure.org/survey/index.php?r=survey/index&sid=989272&lang=en).

### Setups to test with special attention[¶](https://pip.pypa.io/en/stable/user_guide/#setups-to-test-with-special-attention)

-

Requirements files with 100+ packages

-

Installation workflows that involve multiple requirements files

-

Requirements files that include hashes ([Hash-checking Mode](https://pip.pypa.io/en/stable/topics/secure-installs/#hash-checking-mode)) or pinned dependencies (perhaps as output from pip-compile within pip-tools)

-

Using [Constraints Files](https://pip.pypa.io/en/stable/user_guide/#constraints-files)

-

Continuous integration/continuous deployment setups

-

Installing from any kind of version control systems (i.e., Git, Subversion, Mercurial, or CVS), per [VCS Support](https://pip.pypa.io/en/stable/topics/vcs-support/)

-

Installing from source code held in local directories

#### Examples to try[¶](https://pip.pypa.io/en/stable/user_guide/#examples-to-try)

Install:

-

[tensorflow](https://pypi.org/project/tensorflow/)

-

hacking

-

pycodestyle

-

pandas

-

tablib

-

elasticsearch and requests together

-

six and cherrypy together

-

pip install flake8-import-order==0.17.1 flake8==3.5.0 --use-feature=2020-resolver

-

pip install tornado==5.0 sprockets.http==1.5.0 --use-feature=2020-resolver

Try:

-

pip install

-

pip uninstall

-

pip check

-

pip cache

### Tell us about[¶](https://pip.pypa.io/en/stable/user_guide/#tell-us-about)

Specific things we’d love to get feedback on:

-

Cases where the new resolver produces the wrong result, obviously. We hope there won’t be too many of these, but we’d like to trap such bugs before we remove the legacy resolver.

-

Cases where the resolver produced an error when you believe it should have been able to work out what to do.

-

Cases where the resolver gives an error because there’s a problem with your requirements, but you need better information to work out what’s wrong.

-

If you have workarounds to address issues with the current resolver, does the new resolver let you remove those workarounds? Tell us!

Please let us know through the [resolver testing survey](https://tools.simplysecure.org/survey/index.php?r=survey/index&sid=989272&lang=en).

### Deprecation timeline[¶](https://pip.pypa.io/en/stable/user_guide/#deprecation-timeline)

We plan for the resolver changeover to proceed as follows, using [Feature Flags](https://pip.pypa.io/en/stable/development/release-process/#feature-flags) and following our [Release Cadence](https://pip.pypa.io/en/stable/development/release-process/#release-cadence):

-

pip 20.1: an alpha version of the new resolver was available, opt-in, using the optional flag --unstable-feature=resolver. pip defaulted to legacy behavior.

-

pip 20.2: a beta of the new resolver was available, opt-in, using the flag --use-feature=2020-resolver. pip defaulted to legacy behavior. Users of pip 20.2 who want pip to default to using the new resolver can run pip config set global.use-feature 2020-resolver (for more on that and the alternate PIP_USE_FEATURE environment variable option, see [issue 8661](https://github.com/pypa/pip/issues/8661)).

-

pip 20.3: pip defaults to the new resolver in Python 3 environments, but a user can opt-out and choose the old resolver behavior, using the flag --use-deprecated=legacy-resolver. In Python 2 environments, pip defaults to the old resolver, and the new one is available using the flag --use-feature=2020-resolver.

-

pip 21.0: pip uses new resolver by default, and the old resolver is no longer supported. It will be removed after a currently undecided amount of time, as the removal is dependent on pip’s volunteer maintainers’ availability. Python 2 support is removed per our [Python 2 Support](https://pip.pypa.io/en/stable/development/release-process/#python-2-support) policy.

Since this work will not change user-visible behavior described in the pip documentation, this change is not covered by the [Deprecation Policy](https://pip.pypa.io/en/stable/development/release-process/#deprecation-policy).

Attention

The legacy resolver is deprecated and unsupported. New features, such as [Installation Report](https://pip.pypa.io/en/stable/reference/installation-report/), will not work with the legacy resolver and this resolver will be removed in a future release.

### Context and followup[¶](https://pip.pypa.io/en/stable/user_guide/#context-and-followup)

As discussed in [our announcement on the PSF blog](https://pyfound.blogspot.com/2020/03/new-pip-resolver-to-roll-out-this-year.html), the pip team are in the process of developing a new “dependency resolver” (the part of pip that works out what to install based on your requirements).

We’re tracking our rollout in [#6536](https://github.com/pypa/pip/issues/6536) and you can watch for announcements on the [low-traffic packaging announcements list](https://mail.python.org/mailman3/lists/pypi-announce.python.org/) and [the official Python blog](https://blog.python.org/).

Using system trust stores for verifying HTTPS

This is now covered in [HTTPS Certificates](https://pip.pypa.io/en/stable/topics/https-certificates/).
