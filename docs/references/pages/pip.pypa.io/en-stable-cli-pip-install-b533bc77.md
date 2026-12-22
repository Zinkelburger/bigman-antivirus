---
url: "https://pip.pypa.io/en/stable/cli/pip_install/"
title: "pip install - pip documentation v26.3.1ContentsMenuExpandLight modeDark modeAuto light/dark, in light modeAuto light/dark, in dark mode"
captured: "2026-12-22T20:21:36Z"
via: "live"
sha256: "cdc167be5b4c53ec4a4a673ef9d2b661f9fb285efbd1fe8e811eeddc6db49169"
wayback: "https://web.archive.org/web/20261221142317/https://pip.pypa.io/en/stable/cli/pip_install/"
cited_in:
  - "docs/research/hardening.md"
---

# pip install - pip documentation v26.3.1ContentsMenuExpandLight modeDark modeAuto light/dark, in light modeAuto light/dark, in dark mode

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://pip.pypa.io/en/stable/cli/pip_install/>
> Snapshot: <https://web.archive.org/web/20261221142317/https://pip.pypa.io/en/stable/cli/pip_install/>

# pip install[¶](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install)

## Usage[¶](https://pip.pypa.io/en/stable/cli/pip_install/#usage)

Unix/macOS

```
python -m pip install [options] <requirement specifier> [package-index-options] ...
python -m pip install [options] -r <requirements file> [package-index-options] ...
python -m pip install [options] [-e] <vcs project url> ...
python -m pip install [options] [-e] <local project path> ...
python -m pip install [options] <archive url/path> ...

```

Windows

```
py -m pip install [options] <requirement specifier> [package-index-options] ...
py -m pip install [options] -r <requirements file> [package-index-options] ...
py -m pip install [options] [-e] <vcs project url> ...
py -m pip install [options] [-e] <local project path> ...
py -m pip install [options] <archive url/path> ...

```

## Description[¶](https://pip.pypa.io/en/stable/cli/pip_install/#description)

Install packages from:

-

PyPI (and other indexes) using requirement specifiers.

-

VCS project urls.

-

Local project directories.

-

Local or remote source archives.

pip also supports installing from “requirements files”, which provide an easy way to specify a whole environment to be installed.

### Overview[¶](https://pip.pypa.io/en/stable/cli/pip_install/#overview)

pip install has several stages:

-

Identify the base requirements. The user supplied arguments are processed here.

-

Resolve dependencies. What will be installed is determined here.

-

Build wheels. All the dependencies that can be are built into wheels.

-

Install the packages (and uninstall anything being upgraded/replaced).

Note that pip install prefers to leave the installed version as-is unless --upgrade is specified.

### Argument Handling[¶](https://pip.pypa.io/en/stable/cli/pip_install/#argument-handling)

When looking at the items to be installed, pip checks what type of item each is, in the following order:

-

Project or archive URL.

-

Local directory (which must contain a pyproject.toml or setup.py, otherwise pip will report an error).

-

Local file (a sdist or wheel format archive, following the naming conventions for those formats).

-

A [version specifier](https://packaging.python.org/en/latest/specifications/version-specifiers/#version-specifiers).

Each item identified is added to the set of requirements to be satisfied by the install.

### Working Out the Name and Version[¶](https://pip.pypa.io/en/stable/cli/pip_install/#working-out-the-name-and-version)

For each candidate item, pip needs to know the project name and version. For wheels (identified by the .whl file extension) this can be obtained from the filename, as per the Wheel spec. For local directories, or explicitly specified source distributions (sdists), pip determines project metadata using the project’s build backend. For sdists located via an index, the filename is parsed for the name and project version (this is in theory slightly less reliable than obtaining metadata from the distribution, but avoids downloading and processing unnecessary numbers of files).

The [Direct URL requirement syntax](https://packaging.python.org/en/latest/specifications/dependency-specifiers/#dependency-specifiers) can be used to explicitly state the project name (see [VCS Support](https://pip.pypa.io/en/stable/topics/vcs-support/)).

### Satisfying Requirements[¶](https://pip.pypa.io/en/stable/cli/pip_install/#satisfying-requirements)

Once pip has the set of requirements to satisfy, it chooses which version of each requirement to install using the simple rule that the latest version that satisfies the given constraints will be installed (but see [here](https://pip.pypa.io/en/stable/cli/pip_install/#pre-release-versions) for an exception regarding pre-release versions). Where more than one source of the chosen version is available, it is assumed that any source is acceptable (as otherwise the versions would differ).

### Obtaining information about what was installed[¶](https://pip.pypa.io/en/stable/cli/pip_install/#obtaining-information-about-what-was-installed)

The install command has a --report option that will generate a JSON report of what pip has installed. In combination with the --dry-run and --ignore-installed it can be used to resolve a set of requirements without actually installing them.

The report can be written to a file, or to standard output (using --report - in combination with --quiet).

The format of the JSON report is described in [Installation Report](https://pip.pypa.io/en/stable/reference/installation-report/).

### Installation Order[¶](https://pip.pypa.io/en/stable/cli/pip_install/#installation-order)

Note

This section is only about installation order of runtime dependencies, and does not apply to build dependencies (those are specified using the [[build-system] table](https://packaging.python.org/en/latest/specifications/pyproject-toml/#pyproject-build-system-table)).

As of v6.1.0, pip installs dependencies before their dependents, i.e. in “topological order.” This is the only commitment pip currently makes related to order. While it may be coincidentally true that pip will install things in the order of the install arguments or in the order of the items in a requirements file, this is not a promise.

In the event of a dependency cycle (aka “circular dependency”), the current implementation (which might possibly change later) has it such that the first encountered member of the cycle is installed last.

For instance, if quux depends on foo which depends on bar which depends on baz, which depends on foo:

Unix/macOS

```
$ python -m pip install quux
...
Installing collected packages baz, bar, foo, quux

$ python -m pip install bar
...
Installing collected packages foo, baz, bar

```

Windows

```
C:\> py -m pip install quux
...
Installing collected packages baz, bar, foo, quux

C:\> py -m pip install bar
...
Installing collected packages foo, baz, bar

```

Prior to v6.1.0, pip made no commitments about install order.

The decision to install topologically is based on the principle that installations should proceed in a way that leaves the environment usable at each step. This has two main practical benefits:

-

Concurrent use of the environment during the install is more likely to work.

-

A failed install is less likely to leave a broken environment. Although pip would like to support failure rollbacks eventually, in the mean time, this is an improvement.

Although the new install order is not intended to replace (and does not replace) the use of setup_requires to declare build dependencies, it may help certain projects install from sdist (that might previously fail) that fit the following profile:

-

They have build dependencies that are also declared as install dependencies using install_requires.

-

python setup.py egg_info works without their build dependencies being installed.

-

For whatever reason, they don’t or won’t declare their build dependencies using setup_requires.

Requirements File Format

This section has been moved to [Requirements File Format](https://pip.pypa.io/en/stable/reference/requirements-file-format/).

Requirement Specifiers

This section has been moved to [Requirement Specifiers](https://pip.pypa.io/en/stable/reference/requirement-specifiers/).

Per-requirement Overrides

This is now covered in [Requirements File Format](https://pip.pypa.io/en/stable/reference/requirements-file-format/).

### Pre-release Versions[¶](https://pip.pypa.io/en/stable/cli/pip_install/#pre-release-versions)

Starting with v1.4, pip will only install stable versions as specified by [pre-releases](https://www.python.org/dev/peps/pep-0440/#handling-of-pre-releases) by default. If a version cannot be parsed as a [compliant](https://packaging.python.org/en/latest/specifications/version-specifiers/#version-specifiers) version then it is assumed to be a pre-release.

If a Requirement specifier includes a pre-release or development version (e.g. >=0.0.dev0) then pip will allow pre-release and development versions for that requirement. This does not include the != flag.

The pip install command also supports a [--pre](https://pip.pypa.io/en/stable/cli/pip_install/#install-pre) flag that enables installation of pre-releases and development releases.

VCS Support

This is now covered in [VCS Support](https://pip.pypa.io/en/stable/topics/vcs-support/).

### Finding Packages[¶](https://pip.pypa.io/en/stable/cli/pip_install/#finding-packages)

Pip searches for packages on [PyPI](https://pypi.org/) using the [HTTP simple interface](https://pypi.org/simple/), which is documented [here](https://packaging.python.org/specifications/simple-repository-api/) and [there](https://www.python.org/dev/peps/pep-0503/).

Pip offers a number of package index options for modifying how packages are found.

Pip looks for packages in a number of places: on PyPI (or the index given as --index-url, if not disabled via --no-index), in the local filesystem, and in any additional repositories specified via --find-links or --extra-index-url. There is no priority in the locations that are searched. Rather they are all checked, and the “best” match for the requirements (in terms of version number - see the [specification](https://packaging.python.org/en/latest/specifications/version-specifiers/#version-specifiers) for details) is selected.

See the [pip install Examples](https://pip.pypa.io/en/stable/cli/pip_install/#pip-install-examples).

SSL Certificate Verification

This is now covered in [HTTPS Certificates](https://pip.pypa.io/en/stable/topics/https-certificates/).

Caching

This is now covered in [Caching](https://pip.pypa.io/en/stable/topics/caching/).

Wheel Cache

This is now covered in [Caching](https://pip.pypa.io/en/stable/topics/caching/).

Hash checking mode

This is now covered in [Secure installs](https://pip.pypa.io/en/stable/topics/secure-installs/).

Local Project Installs

This is now covered in [Local project installs](https://pip.pypa.io/en/stable/topics/local-project-installs/).

Editable installs

This is now covered in [Local project installs](https://pip.pypa.io/en/stable/topics/local-project-installs/).

Build System Interface

This is now covered in [Build System Interface](https://pip.pypa.io/en/stable/reference/build-system/).

## Options[¶](https://pip.pypa.io/en/stable/cli/pip_install/#options)

-r, --requirement <file>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-r)

Install from the given requirements file. The file or URL can be in pip’s requirements.txt format, or pylock.toml format. Extras may be selected from a pylock.toml file by appending [extras] to the file name. pylock.toml support is experimental. This option can be used multiple times.

(environment variable: PIP_REQUIREMENT)

-c, --constraint <file>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-c)

Constrain versions using the given constraints file. This option can be used multiple times.

(environment variable: PIP_CONSTRAINT)

--build-constraint <file>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-build-constraint)

Constrain build dependencies using the given constraints file. This option can be used multiple times.

(environment variable: PIP_BUILD_CONSTRAINT)

--requirements-from-script <file>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-requirements-from-script)

Install dependencies of the given script file as defined by PEP 723 inline metadata.

(environment variable: PIP_REQUIREMENTS_FROM_SCRIPT)

--no-deps[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-deps)

Don’t install package dependencies.

(environment variable: PIP_NO_DEPS, PIP_NO_DEPENDENCIES)

--only-deps[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-only-deps)

Take only the dependencies of the provided requirements into account, not the requirements themselves. Cannot be used in combination with --no-deps, --group, --requirement, or --requirements-from-script. No user-supplied requirements will be handled, even if they were dependencies of other user-supplied requirements.

(environment variable: PIP_ONLY_DEPS, PIP_ONLY_DEPENDENCIES)

-e, --editable <path/url>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-e)

Install a project in editable mode (i.e. setuptools “develop mode”) from a local project path or a VCS url.

(environment variable: PIP_EDITABLE)

--dry-run[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-dry-run)

Don’t actually install anything, just print what would be. Can be used in combination with --ignore-installed to ‘resolve’ the requirements.

(environment variable: PIP_DRY_RUN)

-t, --target <dir>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-t)

Install packages into <dir>. By default this will not replace existing files/folders in <dir>. Use --upgrade to replace existing packages in <dir> with new versions.

(environment variable: PIP_TARGET)

--platform <platform>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-platform)

Only use wheels compatible with <platform>. Defaults to the platform of the running system. Use this option multiple times to specify multiple platforms supported by the target interpreter.

(environment variable: PIP_PLATFORM)

--python-version <python_version>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-python-version)

The Python interpreter version to use for wheel and “Requires-Python” compatibility checks. Defaults to a version derived from the running interpreter. The version can be specified using up to three dot-separated integers (e.g. “3” for 3.0.0, “3.7” for 3.7.0, or “3.7.3”). A major-minor version can also be given as a string without dots (e.g. “37” for 3.7.0).

(environment variable: PIP_PYTHON_VERSION)

--implementation <implementation>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-implementation)

Only use wheels compatible with Python implementation <implementation>, e.g. ‘pp’, ‘jy’, ‘cp’, or ‘ip’. If not specified, then the current interpreter implementation is used. Use ‘py’ to force implementation-agnostic wheels.

(environment variable: PIP_IMPLEMENTATION)

--abi <abi>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-abi)

Only use wheels compatible with Python abi <abi>, e.g. ‘pypy_41’. If not specified, then the current interpreter abi tag is used. Use this option multiple times to specify multiple abis supported by the target interpreter. Generally you will need to specify --implementation, --platform, and --python-version when using this option.

(environment variable: PIP_ABI)

--user[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-user)

Install to the Python user install directory for your platform. Typically ~/.local/, or %APPDATA%Python on Windows. (See the Python documentation for site.USER_BASE for full details.)

(environment variable: PIP_USER)

--root <dir>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-root)

Install everything relative to this alternate root directory.

(environment variable: PIP_ROOT)

--prefix <dir>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-prefix)

Installation prefix where lib, bin and other top-level folders are placed. Note that the resulting installation may contain scripts and other resources which reference the Python interpreter of pip, and not that of --prefix. See also the --python option if the intention is to install packages into another (possibly pip-free) environment.

(environment variable: PIP_PREFIX)

--src <dir>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-src)

Directory to check out editable projects into. The default in a virtualenv is “<venv path>/src”. The default for global installs is “<current dir>/src”.

(environment variable: PIP_SRC, PIP_SOURCE, PIP_SOURCE_DIR, PIP_SOURCE_DIRECTORY)

-U, --upgrade[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-U)

Upgrade all specified packages to the newest available version. The handling of dependencies depends on the upgrade-strategy used.

(environment variable: PIP_UPGRADE)

--upgrade-strategy <upgrade_strategy>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-upgrade-strategy)

Determines how dependency upgrading should be handled [default: only-if-needed]. “eager” - dependencies are upgraded regardless of whether the currently installed version satisfies the requirements of the upgraded package(s). “only-if-needed” - are upgraded only when they do not satisfy the requirements of the upgraded package(s).

(environment variable: PIP_UPGRADE_STRATEGY)

--force-reinstall[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-force-reinstall)

Reinstall all packages even if they are already up-to-date.

(environment variable: PIP_FORCE_REINSTALL)

-I, --ignore-installed[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-I)

Ignore the installed packages, overwriting them. This can break your system if the existing package is of a different version or was installed with a different package manager!

(environment variable: PIP_IGNORE_INSTALLED)

--ignore-requires-python[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-ignore-requires-python)

Ignore the Requires-Python information.

(environment variable: PIP_IGNORE_REQUIRES_PYTHON)

--no-build-isolation[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-build-isolation)

Disable isolation when building a modern source distribution. Build dependencies specified by PEP 518 must be already installed if this option is used.

(environment variable: PIP_NO_BUILD_ISOLATION)

--check-build-dependencies[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-check-build-dependencies)

Check the build dependencies.

(environment variable: PIP_CHECK_BUILD_DEPENDENCIES)

--break-system-packages[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-break-system-packages)

Allow pip to modify an EXTERNALLY-MANAGED Python installation

(environment variable: PIP_BREAK_SYSTEM_PACKAGES)

-C, --config-settings <settings>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-C)

Configuration settings to be passed to the build backend. Settings take the form KEY=VALUE. Use multiple --config-settings options to pass multiple keys to the backend.

(environment variable: PIP_CONFIG_SETTINGS)

--compile[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-compile)

Compile Python source files to bytecode

(environment variable: PIP_COMPILE)

--no-compile[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-compile)

Do not compile Python source files to bytecode

(environment variable: PIP_NO_COMPILE)

--no-warn-script-location[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-warn-script-location)

Do not warn when installing scripts outside PATH

(environment variable: PIP_NO_WARN_SCRIPT_LOCATION)

--no-warn-conflicts[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-warn-conflicts)

Do not warn about broken dependencies

(environment variable: PIP_NO_WARN_CONFLICTS)

--require-hashes[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-require-hashes)

Require a hash to check each requirement against, for repeatable installs. This option is implied when any package in a requirements file has a --hash option.

(environment variable: PIP_REQUIRE_HASHES)

--no-require-hashes[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-require-hashes)

Do not automatically enable --require-hashes when encountering a requirement with hashes.

(environment variable: PIP_NO_REQUIRE_HASHES)

--progress-bar <progress_bar>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-progress-bar)

Specify whether the progress bar should be used. In ‘auto’ mode, --quiet will suppress all progress bars. [auto, on, off, raw] (default: auto)

(environment variable: PIP_PROGRESS_BAR)

--root-user-action <root_user_action>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-root-user-action)

Action if pip is run as a root user [warn, ignore] (default: warn)

(environment variable: PIP_ROOT_USER_ACTION)

--report <file>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-report)

Generate a JSON file describing what pip did to install the provided requirements. Can be used in combination with --dry-run and --ignore-installed to ‘resolve’ the requirements. When - is used as file name it writes to stdout. When writing to stdout, please combine with the --quiet option to avoid mixing pip logging output with JSON output.

(environment variable: PIP_REPORT)

--group <[path:]group>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-group)

Install a named dependency-group from a “pyproject.toml” or “pylock.toml” file. Named “pylock.<name>.toml” files are also supported. Defaults to using “pyproject.toml” in the current directory.

(environment variable: PIP_GROUP)

--no-clean[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-clean)

Don’t clean up build directories.

(environment variable: PIP_NO_CLEAN)

-i, --index-url <url>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-i)

Base URL of the Python Package Index (default https://pypi.org/simple). This should point to a repository compliant with PEP 503 (the simple repository API) or a local directory laid out in the same format.

(environment variable: PIP_INDEX_URL, PIP_PYPI_URL)

--extra-index-url <url>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-extra-index-url)

Extra URLs of package indexes to use in addition to --index-url. Should follow the same rules as --index-url.

(environment variable: PIP_EXTRA_INDEX_URL)

--no-index[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-index)

Ignore package index (only looking at --find-links URLs instead).

(environment variable: PIP_NO_INDEX)

--refresh-package <refresh_package>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-refresh-package)

Refresh package index information for the given packages instead of using cached responses. Accepts ‘:all:’ to apply to all packages, or a comma-separated list of package names.

(environment variable: PIP_REFRESH_PACKAGE)

-f, --find-links <url>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-f)

If a URL or path to an html file, then parse for links to archives such as sdist (.tar.gz) or wheel (.whl) files. If a local path or file:// URL that’s a directory, then look for archives in the directory listing. Links to VCS project URLs are not supported.

(environment variable: PIP_FIND_LINKS)

--uploaded-prior-to <datetime_or_duration>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-uploaded-prior-to)

Only consider packages uploaded prior to the given value. Accepts an ISO 8601 datetime (e.g., ‘2023-01-01T00:00:00Z’, uses local timezone if none specified) or duration in integer days with syntax P<n>D (e.g., ‘P3D’ for packages uploaded at least 3 days ago). Only effective when using indexes that provide upload-time metadata.

(environment variable: PIP_UPLOADED_PRIOR_TO)

--pre[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-pre)

Include pre-release and development versions. By default, pip only finds stable versions.

(environment variable: PIP_PRE)

--all-releases <release_control>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-all-releases)

Allow all release types (including pre-releases) for a package. Can be supplied multiple times, and each time adds to the existing value. Accepts either “:all:” to allow pre-releases for all packages, “:none:” to empty the set (notice the colons), or one or more package names with commas between them (no colons). Cannot be used with --pre.

(environment variable: PIP_ALL_RELEASES)

--only-final <release_control>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-only-final)

Only allow final releases (no pre-releases) for a package. Can be supplied multiple times, and each time adds to the existing value. Accepts either “:all:” to disable pre-releases for all packages, “:none:” to empty the set, or one or more package names with commas between them. Cannot be used with --pre.

(environment variable: PIP_ONLY_FINAL)

--no-binary <format_control>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-no-binary)

Do not download binary packages. Cached binary packages may still be used. Can be supplied multiple times, and each time adds to the existing value. Accepts either ‘:all:’ to disable all binary packages, ‘:none:’ to empty the set (notice the colons), or one or more package names with commas between them (no colons). Note that some packages are tricky to compile and may fail to install when this option is used on them.

(environment variable: PIP_NO_BINARY)

--only-binary <format_control>[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-only-binary)

Do not use source packages. Can be supplied multiple times, and each time adds to the existing value. Accepts either “:all:” to disable all source packages, “:none:” to empty the set, or one or more package names with commas between them. Packages without binary distributions will fail to install when this option is used on them.

(environment variable: PIP_ONLY_BINARY)

--prefer-binary[¶](https://pip.pypa.io/en/stable/cli/pip_install/#cmdoption-prefer-binary)

Prefer binary packages over source packages, even if the source packages are newer.

(environment variable: PIP_PREFER_BINARY)

## Examples[¶](https://pip.pypa.io/en/stable/cli/pip_install/#examples)

-

Install SomePackage and its dependencies from [PyPI](https://pypi.org/) using [Requirement Specifiers](https://pip.pypa.io/en/stable/reference/requirement-specifiers/#requirement-specifiers)

Unix/macOS

```
python -m pip install SomePackage            # latest version
python -m pip install 'SomePackage==1.0.4'   # specific version
python -m pip install 'SomePackage>=1.0.4'   # minimum version

```

Windows

```
py -m pip install SomePackage            # latest version
py -m pip install "SomePackage==1.0.4"   # specific version
py -m pip install "SomePackage>=1.0.4"   # minimum version

```

-

Install a list of requirements specified in a file. See the [Requirements files](https://pip.pypa.io/en/stable/user_guide/#requirements-files).

Unix/macOS

```
python -m pip install -r requirements.txt

```

Windows

```
py -m pip install -r requirements.txt

```

-

Upgrade an already installed SomePackage to the latest from PyPI.

Unix/macOS

```
python -m pip install --upgrade SomePackage

```

Windows

```
py -m pip install --upgrade SomePackage

```

Note

This will guarantee an update to SomePackage as it is a direct requirement, and possibly upgrade dependencies if their installed versions do not meet the minimum requirements of SomePackage. Any non-requisite updates of its dependencies (indirect requirements) will be affected by the --upgrade-strategy command.

-

Install a local project in “editable” mode. See the section on [Editable Installs](https://pip.pypa.io/en/stable/topics/local-project-installs/#editable-installs).

Unix/macOS

```
python -m pip install -e .                # project in current directory
python -m pip install -e path/to/project  # project in another directory

```

Windows

```
py -m pip install -e .                 # project in current directory
py -m pip install -e path/to/project   # project in another directory

```

-

Install a project from VCS

Unix/macOS

```
python -m pip install 'SomeProject@git+https://git.repo/some_pkg.git@1.3.1'

```

Windows

```
py -m pip install "SomeProject@git+https://git.repo/some_pkg.git@1.3.1"

```

-

Install a project from VCS in “editable” mode. See the sections on [VCS Support](https://pip.pypa.io/en/stable/topics/vcs-support/) and [Editable Installs](https://pip.pypa.io/en/stable/topics/local-project-installs/#editable-installs).

Unix/macOS

```
python -m pip install -e 'SomePackage @ git+https://git.repo/some_pkg.git'          # from git
python -m pip install -e 'SomePackage @ hg+https://hg.repo/some_pkg.git'            # from mercurial
python -m pip install -e 'SomePackage @ svn+svn://svn.repo/some_pkg/trunk/'         # from svn
python -m pip install -e 'SomePackage @ git+https://git.repo/some_pkg.git@feature'  # from 'feature' branch
python -m pip install -e 'SomePackage @ git+https://git.repo/some_repo.git#subdirectory=subdir_path' # install a python package from a repo subdirectory

```

Windows

```
py -m pip install -e "SomePackage @ git+https://git.repo/some_pkg.git"          # from git
py -m pip install -e "SomePackage @ hg+https://hg.repo/some_pkg.git"            # from mercurial
py -m pip install -e "SomePackage @ svn+svn://svn.repo/some_pkg/trunk/"         # from svn
py -m pip install -e "SomePackage @ git+https://git.repo/some_pkg.git@feature"  # from 'feature' branch
py -m pip install -e "SomePackage @ git+https://git.repo/some_repo.git#subdirectory=subdir_path" # install a python package from a repo subdirectory

```

-

Install a package with extras, i.e., optional dependencies ([specification](https://packaging.python.org/en/latest/specifications/dependency-specifiers/#dependency-specifiers)).

Unix/macOS

```
python -m pip install 'SomePackage[PDF]'
python -m pip install 'SomePackage[PDF] @ git+https://git.repo/SomePackage@main#subdirectory=subdir_path'
python -m pip install '.[PDF]'  # project in current directory
python -m pip install 'SomePackage[PDF]==3.0'
python -m pip install 'SomePackage[PDF,EPUB]'  # multiple extras

```

Windows

```
py -m pip install "SomePackage[PDF]"
py -m pip install "SomePackage[PDF] @ git+https://git.repo/SomePackage@main#subdirectory=subdir_path"
py -m pip install ".[PDF]"  # project in current directory
py -m pip install "SomePackage[PDF]==3.0"
py -m pip install "SomePackage[PDF,EPUB]"  # multiple extras

```

-

Install a particular source archive file.

Unix/macOS

```
python -m pip install './downloads/SomePackage-1.0.4.tar.gz'
python -m pip install 'http://my.package.repo/SomePackage-1.0.4.zip'

```

Windows

```
py -m pip install "./downloads/SomePackage-1.0.4.tar.gz"
py -m pip install "http://my.package.repo/SomePackage-1.0.4.zip"

```

-

Install a particular source archive file following direct references ([specification](https://packaging.python.org/en/latest/specifications/dependency-specifiers/#dependency-specifiers)).

Unix/macOS

```
python -m pip install 'SomeProject@http://my.package.repo/SomeProject-1.2.3-py33-none-any.whl'
python -m pip install 'SomeProject @ http://my.package.repo/SomeProject-1.2.3-py33-none-any.whl'
python -m pip install 'SomeProject@http://my.package.repo/1.2.3.tar.gz'

```

Windows

```
py -m pip install "SomeProject@http://my.package.repo/SomeProject-1.2.3-py33-none-any.whl"
py -m pip install "SomeProject @ http://my.package.repo/SomeProject-1.2.3-py33-none-any.whl"
py -m pip install "SomeProject@http://my.package.repo/1.2.3.tar.gz"

```

-

Install from alternative package repositories.

Install from a different index, and not [PyPI](https://pypi.org/)

Unix/macOS

```
python -m pip install --index-url http://my.package.repo/simple/ SomePackage

```

Windows

```
py -m pip install --index-url http://my.package.repo/simple/ SomePackage

```

Install from a local flat directory containing archives (and don’t scan indexes):

Unix/macOS

```
python -m pip install --no-index --find-links=file:///local/dir/ SomePackage
python -m pip install --no-index --find-links=/local/dir/ SomePackage
python -m pip install --no-index --find-links=relative/dir/ SomePackage

```

Windows

```
py -m pip install --no-index --find-links=file:///local/dir/ SomePackage
py -m pip install --no-index --find-links=/local/dir/ SomePackage
py -m pip install --no-index --find-links=relative/dir/ SomePackage

```

Search an additional index during install, in addition to [PyPI](https://pypi.org/)

Warning

Using the --extra-index-url option to search for packages which are not in the main repository (for example, private packages) is unsafe. This is a class of security issue known as [dependency confusion](https://azure.microsoft.com/en-us/resources/3-ways-to-mitigate-risk-using-private-package-feeds/): an attacker can publish a package with the same name to a public index, which may then be chosen instead of your private package.

Unix/macOS

```
python -m pip install --extra-index-url http://my.package.repo/simple SomePackage

```

Windows

```
py -m pip install --extra-index-url http://my.package.repo/simple SomePackage

```

-

Find pre-release and development versions, in addition to stable versions. By default, pip only finds stable versions.

Unix/macOS

```
python -m pip install --pre SomePackage

```

Windows

```
py -m pip install --pre SomePackage

```

-

Install packages from source.

Do not use any binary packages

Unix/macOS

```
python -m pip install SomePackage1 SomePackage2 --no-binary :all:

```

Windows

```
py -m pip install SomePackage1 SomePackage2 --no-binary :all:

```

Specify SomePackage1 to be installed from source:

Unix/macOS

```
python -m pip install SomePackage1 SomePackage2 --no-binary SomePackage1

```

Windows

```
py -m pip install SomePackage1 SomePackage2 --no-binary SomePackage1

```
