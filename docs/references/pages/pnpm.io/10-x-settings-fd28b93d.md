---
url: "https://pnpm.io/10.x/settings"
title: "Settings (pnpm-workspace.yaml) | pnpm"
site: "pnpm"
captured: "2026-12-22T20:21:40Z"
via: "live"
sha256: "fc83352da5901e7cb42d7b4df0b963a5a7528c38c2d83095503f58b8ea3e2259"
wayback: "https://web.archive.org/web/20260908050614/https://pnpm.io/10.x/settings"
cited_in:
  - "docs/research/hardening.md"
---

# Settings (pnpm-workspace.yaml) | pnpm

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://pnpm.io/10.x/settings>
> Snapshot: <https://web.archive.org/web/20260908050614/https://pnpm.io/10.x/settings>

# Settings (pnpm-workspace.yaml)

pnpm gets its configuration from the command line, environment variables, pnpm-workspace.yaml, and .npmrc files.

The pnpm config command can be used to read and edit the contents of the project and global configuration files.

The relevant configuration files are:

- Per-project configuration file: /path/to/my/project/pnpm-workspace.yaml
- [Global configuration file](https://pnpm.io/10.x/cli/config)

Note

Authorization-related settings are handled via [.npmrc](https://pnpm.io/10.x/npmrc).

Values in the configuration files may contain env variables using the ${NAME} syntax. The env variables may also be specified with default values. Using ${NAME-fallback} will return fallback if NAME isn't set. ${NAME:-fallback} will return fallback if NAME isn't set, or is an empty string.

Since v10.34.2, env variables are not expanded in the registry setting of pnpm-workspace.yaml; a value containing a ${...} placeholder is ignored. See [Environment variables](https://pnpm.io/10.x/npmrc#environment-variables) for the rationale and migration options.

## Dependency Resolution[#](https://pnpm.io/10.x/settings#dependency-resolution)

### overrides[#](https://pnpm.io/10.x/settings#overrides)

This field allows you to instruct pnpm to override any dependency in the dependency graph. This is useful for enforcing all your packages to use a single version of a dependency, backporting a fix, replacing a dependency with a fork, or removing an unused dependency.

Note that the overrides field can only be set at the root of the project.

An example of the overrides field:

```
overrides:
  "foo": "^1.0.0"
  "quux": "npm:@myorg/quux@^1.0.0"
  "bar@^2.1.0": "3.0.0"
  "qar@1>zoo": "2"

```

You may specify the package the overridden dependency belongs to by separating the package selector from the dependency selector with a ">", for example qar@1>zoo will only override the zoo dependency of qar@1, not for any other dependencies.

An override may be defined as a reference to a direct dependency's spec. This is achieved by prefixing the name of the dependency with a $:

package.json

```
{
  "dependencies": {
    "foo": "^1.0.0"
  }
}

```

pnpm-workspace.yaml

```
overrides:
  foo: "$foo"

```

The referenced package does not need to match the overridden one:

pnpm-workspace.yaml

```
overrides:
  bar: "$foo"

```

If you find that your use of a certain package doesn't require one of its dependencies, you may use - to remove it. For example, if package foo@1.0.0 requires a large package named bar for a function that you don't use, removing it could reduce install time:

```
overrides:
  "foo@1.0.0>bar": "-"

```

This feature is especially useful with optionalDependencies, where most optional packages can be safely skipped.

### packageExtensions[#](https://pnpm.io/10.x/settings#packageextensions)

The packageExtensions fields offer a way to extend the existing package definitions with additional information. For example, if react-redux should have react-dom in its peerDependencies but it has not, it is possible to patch react-redux using packageExtensions:

```
packageExtensions:
  react-redux:
    peerDependencies:
      react-dom: "*"

```

The keys in packageExtensions are package names or package names and semver ranges, so it is possible to patch only some versions of a package:

```
packageExtensions:
  react-redux@1:
    peerDependencies:
      react-dom: "*"

```

The following fields may be extended using packageExtensions: dependencies, optionalDependencies, peerDependencies, and peerDependenciesMeta.

A bigger example:

```
packageExtensions:
  express@1:
    optionalDependencies:
      typescript: "2"
  fork-ts-checker-webpack-plugin:
    dependencies:
      "@babel/core": "1"
    peerDependencies:
      eslint: ">= 6"
    peerDependenciesMeta:
      eslint:
        optional: true

```

Tip

Together with Yarn, we maintain a database of packageExtensions to patch broken packages in the ecosystem. If you use packageExtensions, consider sending a PR upstream and contributing your extension to the [@yarnpkg/extensions](https://github.com/yarnpkg/berry/blob/master/packages/yarnpkg-extensions/sources/index.ts) database.

### allowedDeprecatedVersions[#](https://pnpm.io/10.x/settings#alloweddeprecatedversions)

This setting allows muting deprecation warnings of specific packages.

Example:

```
allowedDeprecatedVersions:
  express: "1"
  request: "*"

```

With the above configuration pnpm will not print deprecation warnings about any version of request and about v1 of express.

### updateConfig[#](https://pnpm.io/10.x/settings#updateconfig)

#### updateConfig.ignoreDependencies[#](https://pnpm.io/10.x/settings#updateconfigignoredependencies)

Sometimes you can't update a dependency. For instance, the latest version of the dependency started to use ESM but your project is not yet in ESM. Annoyingly, such a package will be always printed out by the pnpm outdated command and updated, when running pnpm update --latest. However, you may list packages that you don't want to upgrade in the ignoreDependencies field:

```
updateConfig:
  ignoreDependencies:
  - load-json-file

```

Patterns are also supported, so you may ignore any packages from a scope: @babel/*.

### supportedArchitectures[#](https://pnpm.io/10.x/settings#supportedarchitectures)

You can specify architectures for which you'd like to install optional dependencies, even if they don't match the architecture of the system running the install.

For example, the following configuration tells to install optional dependencies for Windows x64:

```
supportedArchitectures:
  os:
  - win32
  cpu:
  - x64

```

Whereas this configuration will install optional dependencies for Windows, macOS, and the architecture of the system currently running the install. It includes artifacts for both x64 and arm64 CPUs:

```
supportedArchitectures:
  os:
  - win32
  - darwin
  - current
  cpu:
  - x64
  - arm64

```

Additionally, supportedArchitectures also supports specifying the libc of the system.

### ignoredOptionalDependencies[#](https://pnpm.io/10.x/settings#ignoredoptionaldependencies)

If an optional dependency has its name included in this array, it will be skipped. For example:

```
ignoredOptionalDependencies:
- fsevents
- "@esbuild/*"

```

### minimumReleaseAge[#](https://pnpm.io/10.x/settings#minimumreleaseage)

Added in: v10.16.0

- Default: 0
- Type: number (minutes)

To reduce the risk of installing compromised or defective packages, you can delay the installation of newly published versions. In most cases, malicious releases are discovered and removed from the registry within an hour.

minimumReleaseAge defines the minimum number of minutes that must pass after a version is published before pnpm will install it. This applies to all dependencies, including transitive ones.

For example, the following setting ensures that only packages released at least one day ago can be installed:

```
minimumReleaseAge: 1440

```

### minimumReleaseAgeExclude[#](https://pnpm.io/10.x/settings#minimumreleaseageexclude)

Added in: v10.16.0

- Default: undefined
- Type: string[]

If you set minimumReleaseAge but need certain dependencies to always install the newest version immediately, you can list them under minimumReleaseAgeExclude. The exclusion works by package name and applies to all versions of that package.

Example:

```
minimumReleaseAge: 1440
minimumReleaseAgeExclude:
- webpack
- react

```

In this case, all dependencies must be at least a day old, except webpack and react, which are installed immediately upon release.

Added in: v10.17.0

You may also use patterns. For instance, allow all packages from your org:

```
minimumReleaseAge: 1440
minimumReleaseAgeExclude:
- '@myorg/*'

```

Added in: v10.19.0

You may also exempt specific versions (or a list of specific versions using a disjunction with ||). This allows pinning exceptions to mature-time rules:

```
minimumReleaseAge: 1440
minimumReleaseAgeExclude:
- nx@21.6.5
- webpack@4.47.0 || 5.102.1

```

### trustPolicy[#](https://pnpm.io/10.x/settings#trustpolicy)

Added in: v10.21.0

- Default: off
- Type: no-downgrade | off

When set to no-downgrade, pnpm will fail if a package's trust level has decreased compared to previous releases. For example, if a package was previously published by a trusted publisher but now only has provenance or no trust evidence, installation will fail. This helps prevent installing potentially compromised versions. Trust checks are based solely on publish date, not semver. A package cannot be installed if any earlier-published version had stronger trust evidence. Starting in v10.24.0, prerelease versions are ignored when evaluating trust evidence for a non-prerelease install, so a trusted prerelease cannot block a stable release that lacks trust evidence.

### trustPolicyExclude[#](https://pnpm.io/10.x/settings#trustpolicyexclude)

Added in: v10.22.0

- Default: []
- Type: string[]

A list of package selectors that should be excluded from the trust policy check. This allows you to install specific packages or versions even if they don't satisfy the trustPolicy requirement.

For example:

```
trustPolicy: no-downgrade
trustPolicyExclude:
  - 'chokidar@4.0.3'
  - 'webpack@4.47.0 || 5.102.1'
  - '@babel/core@7.28.5'

```

### trustPolicyIgnoreAfter[#](https://pnpm.io/10.x/settings#trustpolicyignoreafter)

Added in: v10.27.0

- Default: undefined
- Type: number (minutes)

Allows ignoring the trust policy check for packages published more than the specified number of minutes ago. This is useful when enabling strict trust policies, as it allows older versions of packages (which may lack a process for publishing with signatures or provenance) to be installed without manual exclusion, assuming they are safe due to their age.

### blockExoticSubdeps[#](https://pnpm.io/10.x/settings#blockexoticsubdeps)

Added in: v10.26.0

- Default: false
- Type: Boolean

When set to true, only direct dependencies (those listed in your root package.json) may use exotic sources (like git repositories or direct tarball URLs). All transitive dependencies must be resolved from a trusted source, such as the configured registry, local file paths, workspace links, or trusted GitHub repositories (node, bun, deno).

This setting helps secure the dependency supply chain by preventing transitive dependencies from pulling in code from untrusted locations.

Exotic sources include:

- Git repositories (git+ssh://...)
- Direct URL links to tarballs (https://.../package.tgz)

## Dependency Hoisting Settings[#](https://pnpm.io/10.x/settings#dependency-hoisting-settings)

### hoist[#](https://pnpm.io/10.x/settings#hoist)

- Default: true
- Type: boolean

When true, all dependencies are hoisted to node_modules/.pnpm/node_modules. This makes unlisted dependencies accessible to all packages inside node_modules.

### hoistWorkspacePackages[#](https://pnpm.io/10.x/settings#hoistworkspacepackages)

- Default: true
- Type: boolean

When true, packages from the workspaces are symlinked to either <workspace_root>/node_modules/.pnpm/node_modules or to <workspace_root>/node_modules depending on other hoisting settings (hoistPattern and publicHoistPattern).

### hoistPattern[#](https://pnpm.io/10.x/settings#hoistpattern)

- Default: ['*']
- Type: string[]

Tells pnpm which packages should be hoisted to node_modules/.pnpm/node_modules. By default, all packages are hoisted - however, if you know that only some flawed packages have phantom dependencies, you can use this option to exclusively hoist the phantom dependencies (recommended).

For instance:

```
hoistPattern:
- "*eslint*"
- "*babel*"

```

You may also exclude patterns from hoisting using !.

For instance:

```
hoistPattern:
- "*types*"
- "!@types/react"

```

### publicHoistPattern[#](https://pnpm.io/10.x/settings#publichoistpattern)

- Default: []
- Type: string[]

Unlike hoistPattern, which hoists dependencies to a hidden modules directory inside the virtual store, publicHoistPattern hoists dependencies matching the pattern to the root modules directory. Hoisting to the root modules directory means that application code will have access to phantom dependencies, even if they modify the resolution strategy improperly.

This setting is useful when dealing with some flawed pluggable tools that don't resolve dependencies properly.

For instance:

```
publicHoistPattern:
- "*plugin*"

```

Note: Setting shamefullyHoist to true is the same as setting publicHoistPattern to *.

You may also exclude patterns from hoisting using !.

For instance:

```
publicHoistPattern:
- "*types*"
- "!@types/react"

```

### shamefullyHoist[#](https://pnpm.io/10.x/settings#shamefullyhoist)

- Default: false
- Type: Boolean

By default, pnpm creates a semistrict node_modules, meaning dependencies have access to undeclared dependencies but modules outside of node_modules do not. With this layout, most of the packages in the ecosystem work with no issues. However, if some tooling only works when the hoisted dependencies are in the root of node_modules, you can set this to true to hoist them for you.

## Node-Modules Settings[#](https://pnpm.io/10.x/settings#node-modules-settings)

### modulesDir[#](https://pnpm.io/10.x/settings#modulesdir)

- Default: node_modules
- Type: path

The directory in which dependencies will be installed (instead of node_modules).

### nodeLinker[#](https://pnpm.io/10.x/settings#nodelinker)

- Default: isolated
- Type: isolated, hoisted, pnp

Defines what linker should be used for installing Node packages.

- isolated - dependencies are symlinked from a virtual store at node_modules/.pnpm.
- hoisted - a flat node_modules without symlinks is created. Same as the node_modules created by npm or Yarn Classic. One of Yarn's libraries is used for hoisting, when this setting is used. Legitimate reasons to use this setting:

- Your tooling doesn't work well with symlinks. A React Native project will most probably only work if you use a hoisted node_modules.
- Your project is deployed to a serverless hosting provider. Some serverless providers (for instance, AWS Lambda) don't support symlinks. An alternative solution for this problem is to bundle your application before deployment.
- If you want to publish your package with ["bundledDependencies"](https://docs.npmjs.com/cli/v8/configuring-npm/package-json#bundleddependencies).
- If you are running Node.js with the [--preserve-symlinks](https://nodejs.org/api/cli.html#cli_preserve_symlinks) flag.

- pnp - no node_modules. Plug'n'Play is an innovative strategy for Node that is [used by Yarn Berry](https://yarnpkg.com/features/pnp). It is recommended to also set symlink setting to false when using pnp as your linker.

### symlink[#](https://pnpm.io/10.x/settings#symlink)

- Default: true
- Type: Boolean

When symlink is set to false, pnpm creates a virtual store directory without any symlinks. It is a useful setting together with nodeLinker=pnp.

### enableModulesDir[#](https://pnpm.io/10.x/settings#enablemodulesdir)

- Default: true
- Type: Boolean

When false, pnpm will not write any files to the modules directory (node_modules). This is useful for when the modules directory is mounted with filesystem in userspace (FUSE). There is an experimental CLI that allows you to mount a modules directory with FUSE: [@pnpm/mount-modules](https://www.npmjs.com/package/@pnpm/mount-modules).

### confirmModulesPurge[#](https://pnpm.io/10.x/settings#confirmmodulespurge)

- Default: true
- Type: Boolean

Controls whether pnpm asks for confirmation before removing the contents of an incompatible modules directory and reinstalling it from scratch. When false, pnpm recreates the modules directory without prompting. In CI, confirmation is disabled automatically.

### virtualStoreDir[#](https://pnpm.io/10.x/settings#virtualstoredir)

- Default: node_modules/.pnpm
- Types: path

The directory with links to the store. All direct and indirect dependencies of the project are linked into this directory.

This is a useful setting that can solve issues with long paths on Windows. If you have some dependencies with very long paths, you can select a virtual store in the root of your drive (for instance C:\my-project-store).

Or you can set the virtual store to .pnpm and add it to .gitignore. This will make stacktraces cleaner as paths to dependencies will be one directory higher.

NOTE: the virtual store cannot be shared between several projects. Every project should have its own virtual store (except for in workspaces where the root is shared).

### virtualStoreDirMaxLength[#](https://pnpm.io/10.x/settings#virtualstoredirmaxlength)

- Default:

- On Linux/macOS: 120
- On Windows: 60

- Types: number

Sets the maximum allowed length of directory names inside the virtual store directory (node_modules/.pnpm). You may set this to a lower number if you encounter long path issues on Windows.

### packageImportMethod[#](https://pnpm.io/10.x/settings#packageimportmethod)

- Default: auto
- Type: auto, hardlink, copy, clone, clone-or-copy

Controls the way packages are imported from the store (if you want to disable symlinks inside node_modules, then you need to change the [nodeLinker](https://pnpm.io/10.x/settings#nodeLinker) setting, not this one).

- auto - try to clone packages from the store. If cloning is not supported then hardlink packages from the store. If neither cloning nor linking is possible, fall back to copying
- hardlink - hard link packages from the store
- clone-or-copy - try to clone packages from the store. If cloning is not supported then fall back to copying
- copy - copy packages from the store
- clone - clone (AKA copy-on-write or reference link) packages from the store

Cloning is the best way to write packages to node_modules. It is the fastest way and safest way. When cloning is used, you may edit files in your node_modules and they will not be modified in the central content-addressable store.

Unfortunately, not all file systems support cloning. We recommend using a copy-on-write (CoW) file system (for instance, Btrfs instead of Ext4 on Linux) for the best experience with pnpm.

### modulesCacheMaxAge[#](https://pnpm.io/10.x/settings#modulescachemaxage)

- Default: 10080 (7 days in minutes)
- Type: number

The time in minutes after which orphan packages from the modules directory should be removed. pnpm keeps a cache of packages in the modules directory. This boosts installation speed when switching branches or downgrading dependencies.

### dlxCacheMaxAge[#](https://pnpm.io/10.x/settings#dlxcachemaxage)

- Default: 1440 (1 day in minutes)
- Type: number

The time in minutes after which dlx cache expires. After executing a dlx command, pnpm keeps a cache that omits the installation step for subsequent calls to the same dlx command.

### enableGlobalVirtualStore[#](https://pnpm.io/10.x/settings#enableglobalvirtualstore)

Added in: v10.12.1

- Default: false (always false in CI)
- Type: Boolean
- Status: Experimental

When enabled, node_modules contains only symlinks to a central virtual store, rather than to node_modules/.pnpm. By default, this central store is located at <store-path>/links (use pnpm store path to find <store-path>).

In the central virtual store, each package is hard linked into a directory whose name is the hash of its dependency graph. As a result, all projects on the system can symlink their dependencies from this shared location on disk. This approach is conceptually similar to how [NixOS manages packages](https://nixos.org/guides/how-nix-works/), using dependency graph hashes to create isolated and shareable package directories in the Nix store.

This should not be confused with the global content-addressable store. The actual package files are still hard linked from the content-addressable store—but instead of being linked directly into node_modules/.pnpm, they are linked into the global virtual store.

Using a global virtual store can significantly speed up installations when a warm cache is available. However, in CI environments (where caches are typically absent), it may slow down installation. If pnpm detects that it is running in CI, this setting is automatically disabled.

Important

To support hoisted dependencies when using a global virtual store, pnpm relies on the NODE_PATH environment variable. This allows Node.js to resolve packages from the hoisted node_modules directory. However, this workaround does not work with ESM modules, because Node.js no longer respects NODE_PATH when using ESM.

If your dependencies are ESM and they import packages not declared in their own package.json (which is considered bad practice), you’ll likely run into resolution errors. There are two ways to fix this:

- Use [packageExtensions](https://pnpm.io/10.x/settings#packageextensions) to explicitly add the missing dependencies.
- Add the [@pnpm/plugin-esm-node-path](https://github.com/pnpm/plugin-esm-node-path) config dependency to your project. This plugin registers a custom ESM loader that restores NODE_PATH support for ESM, allowing hoisted dependencies to be resolved correctly.

## Store Settings[#](https://pnpm.io/10.x/settings#store-settings)

### storeDir[#](https://pnpm.io/10.x/settings#storedir)

- Default:

- If the $PNPM_HOME env variable is set, then $PNPM_HOME/store
- If the $XDG_DATA_HOME env variable is set, then $XDG_DATA_HOME/pnpm/store
- On Windows: ~/AppData/Local/pnpm/store
- On macOS: ~/Library/pnpm/store
- On Linux: ~/.local/share/pnpm/store

- Type: path

The location where all the packages are saved on the disk.

The store should be always on the same disk on which installation is happening, so there will be one store per disk. If there is a home directory on the current disk, then the store is created inside it. If there is no home on the disk, then the store is created at the root of the filesystem. For example, if installation is happening on a filesystem mounted at /mnt, then the store will be created at /mnt/.pnpm-store. The same goes for Windows systems.

It is possible to set a store from a different disk but in that case pnpm will copy packages from the store instead of hard-linking them, as hard links are only possible on the same filesystem.

Important

The pnpm store is intended to be shared only between mutually trusted users, jobs, and processes. If you configure a shared storeDir, protect it with filesystem permissions so untrusted users cannot write to it. The store is part of pnpm's trust domain: packages may be hard linked from it, and the store index (index.db) records the hashes used to verify cached files.

### verifyStoreIntegrity[#](https://pnpm.io/10.x/settings#verifystoreintegrity)

- Default: true
- Type: Boolean

By default, if a file in the store has been modified, the content of this file is checked before linking it to a project's node_modules. If verifyStoreIntegrity is set to false, files in the content-addressable store will not be checked during installation.

This setting helps detect accidental store corruption. It does not make a store that is writable by untrusted users safe, because an attacker who can write to the store can alter both cached package contents and the metadata used to verify them.

### useRunningStoreServer[#](https://pnpm.io/10.x/settings#userunningstoreserver)

Danger

Deprecated feature

- Default: false
- Type: Boolean

Only allows installation with a store server. If no store server is running, installation will fail.

### strictStorePkgContentCheck[#](https://pnpm.io/10.x/settings#strictstorepkgcontentcheck)

- Default: true
- Type: Boolean

Some registries allow the exact same content to be published under different package names and/or versions. This breaks the validity checks of packages in the store. To avoid errors when verifying the names and versions of such packages in the store, you may set the strictStorePkgContentCheck setting to false.

## Lockfile Settings[#](https://pnpm.io/10.x/settings#lockfile-settings)

### lockfile[#](https://pnpm.io/10.x/settings#lockfile)

- Default: true
- Type: Boolean

When set to false, pnpm won't read or generate a pnpm-lock.yaml file.

### preferFrozenLockfile[#](https://pnpm.io/10.x/settings#preferfrozenlockfile)

- Default: true
- Type: Boolean

When set to true and the available pnpm-lock.yaml satisfies the package.json dependencies directive, a headless installation is performed. A headless installation skips all dependency resolution as it does not need to modify the lockfile.

### lockfileIncludeTarballUrl[#](https://pnpm.io/10.x/settings#lockfileincludetarballurl)

- Default: false
- Type: Boolean

Add the full URL to the package's tarball to every entry in pnpm-lock.yaml.

### gitBranchLockfile[#](https://pnpm.io/10.x/settings#gitbranchlockfile)

- Default: false
- Type: Boolean

When set to true, the generated lockfile name after installation will be named based on the current branch name to completely avoid merge conflicts. For example, if the current branch name is feature-foo, the corresponding lockfile name will be pnpm-lock.feature-foo.yaml instead of pnpm-lock.yaml. It is typically used in conjunction with the command line argument --merge-git-branch-lockfiles or by setting mergeGitBranchLockfilesBranchPattern in the pnpm-workspace.yaml file.

### mergeGitBranchLockfilesBranchPattern[#](https://pnpm.io/10.x/settings#mergegitbranchlockfilesbranchpattern)

- Default: null
- Type: Array or null

This configuration matches the current branch name to determine whether to merge all git branch lockfile files. By default, you need to manually pass the --merge-git-branch-lockfiles command line parameter. This configuration allows this process to be automatically completed.

For instance:

```
mergeGitBranchLockfilesBranchPattern:
- main
- release*

```

You may also exclude patterns using !.

### peersSuffixMaxLength[#](https://pnpm.io/10.x/settings#peerssuffixmaxlength)

- Default: 1000
- Type: number

Max length of the peer IDs suffix added to dependency keys in the lockfile. If the suffix is longer, it is replaced with a hash.

## Request Settings[#](https://pnpm.io/10.x/settings#request-settings)

### gitShallowHosts[#](https://pnpm.io/10.x/settings#gitshallowhosts)

- Default: ['github.com', 'gist.github.com', 'gitlab.com', 'bitbucket.com', 'bitbucket.org']
- Type: string[]

When fetching dependencies that are Git repositories, if the host is listed in this setting, pnpm will use shallow cloning to fetch only the needed commit, not all the history.

### networkConcurrency[#](https://pnpm.io/10.x/settings#networkconcurrency)

- Default: auto (workers × 3 clamped to 16-64)
- Type: Number

Controls the maximum number of HTTP(S) requests to process simultaneously.

As of v10.24.0, pnpm automatically selects a value between 16 and 64 based on the number of workers (networkConcurrency = clamp(workers × 3, 16, 64)). Set this value explicitly to override the automatic scaling.

### fetchRetries[#](https://pnpm.io/10.x/settings#fetchretries)

- Default: 2
- Type: Number

How many times to retry if pnpm fails to fetch from the registry.

### fetchRetryFactor[#](https://pnpm.io/10.x/settings#fetchretryfactor)

- Default: 10
- Type: Number

The exponential factor for retry backoff.

### fetchRetryMintimeout[#](https://pnpm.io/10.x/settings#fetchretrymintimeout)

- Default: 10000 (10 seconds)
- Type: Number

The minimum (base) timeout for retrying requests.

### fetchRetryMaxtimeout[#](https://pnpm.io/10.x/settings#fetchretrymaxtimeout)

- Default: 60000 (1 minute)
- Type: Number

The maximum fallback timeout to ensure the retry factor does not make requests too long.

### fetchTimeout[#](https://pnpm.io/10.x/settings#fetchtimeout)

- Default: 60000 (1 minute)
- Type: Number

The maximum amount of time to wait for HTTP requests to complete.

### fetchWarnTimeoutMs[#](https://pnpm.io/10.x/settings#fetchwarntimeoutms)

Added in: v10.18.0

- Default: 10000 ms (10 seconds)
- Type: Number

A warning message is displayed if a metadata request to the registry takes longer than the specified threshold (in milliseconds).

### fetchMinSpeedKiBps[#](https://pnpm.io/10.x/settings#fetchminspeedkibps)

Added in: v10.18.0

- Default: 50 KiB/s
- Type: Number

A warning message is displayed if the download speed of a tarball from the registry falls below the specified threshold (in KiB/s).

## Peer Dependency Settings[#](https://pnpm.io/10.x/settings#peer-dependency-settings)

### autoInstallPeers[#](https://pnpm.io/10.x/settings#autoinstallpeers)

- Default: true
- Type: Boolean

When true, any missing non-optional peer dependencies are automatically installed.

#### Version Conflicts[#](https://pnpm.io/10.x/settings#version-conflicts)

If there are conflicting version requirements for a peer dependency from different packages, pnpm will not install any version of the conflicting peer dependency automatically. Instead, a warning is printed. For example, if one dependency requires react@^16.0.0 and another requires react@^17.0.0, these requirements conflict, and no automatic installation will occur.

#### Conflict Resolution[#](https://pnpm.io/10.x/settings#conflict-resolution)

In case of a version conflict, you'll need to evaluate which version of the peer dependency to install yourself, or update the dependencies to align their peer dependency requirements.

### dedupePeerDependents[#](https://pnpm.io/10.x/settings#dedupepeerdependents)

- Default: true
- Type: Boolean

When this setting is set to true, packages with peer dependencies will be deduplicated after peers resolution.

For instance, let's say we have a workspace with two projects and both of them have webpack in their dependencies. webpack has esbuild in its optional peer dependencies, and one of the projects has esbuild in its dependencies. In this case, pnpm will link two instances of webpack to the node_modules/.pnpm directory: one with esbuild and another one without it:

```
node_modules
  .pnpm
    webpack@1.0.0_esbuild@1.0.0
    webpack@1.0.0
project1
  node_modules
    webpack -> ../../node_modules/.pnpm/webpack@1.0.0/node_modules/webpack
project2
  node_modules
    webpack -> ../../node_modules/.pnpm/webpack@1.0.0_esbuild@1.0.0/node_modules/webpack
    esbuild

```

This makes sense because webpack is used in two projects, and one of the projects doesn't have esbuild, so the two projects cannot share the same instance of webpack. However, this is not what most developers expect, especially since in a hoisted node_modules, there would only be one instance of webpack. Therefore, you may now use the dedupePeerDependents setting to deduplicate webpack when it has no conflicting peer dependencies (explanation at the end). In this case, if we set dedupePeerDependents to true, both projects will use the same webpack instance, which is the one that has esbuild resolved:

```
node_modules
  .pnpm
    webpack@1.0.0_esbuild@1.0.0
project1
  node_modules
    webpack -> ../../node_modules/.pnpm/webpack@1.0.0_esbuild@1.0.0/node_modules/webpack
project2
  node_modules
    webpack -> ../../node_modules/.pnpm/webpack@1.0.0_esbuild@1.0.0/node_modules/webpack
    esbuild

```

What are conflicting peer dependencies? By conflicting peer dependencies we mean a scenario like the following one:

```
node_modules
  .pnpm
    webpack@1.0.0_react@16.0.0_esbuild@1.0.0
    webpack@1.0.0_react@17.0.0
project1
  node_modules
    webpack -> ../../node_modules/.pnpm/webpack@1.0.0/node_modules/webpack
    react (v17)
project2
  node_modules
    webpack -> ../../node_modules/.pnpm/webpack@1.0.0_esbuild@1.0.0/node_modules/webpack
    esbuild
    react (v16)

```

In this case, we cannot dedupe webpack as webpack has react in its peer dependencies and react is resolved from two different versions in the context of the two projects.

### strictPeerDependencies[#](https://pnpm.io/10.x/settings#strictpeerdependencies)

- Default: false
- Type: Boolean

If this is enabled, commands will fail if there is a missing or invalid peer dependency in the tree.

### resolvePeersFromWorkspaceRoot[#](https://pnpm.io/10.x/settings#resolvepeersfromworkspaceroot)

- Default: true
- Type: Boolean

When enabled, dependencies of the root workspace project are used to resolve peer dependencies of any projects in the workspace. It is a useful feature as you can install your peer dependencies only in the root of the workspace, and you can be sure that all projects in the workspace use the same versions of the peer dependencies.

### peerDependencyRules[#](https://pnpm.io/10.x/settings#peerdependencyrules)

#### peerDependencyRules.ignoreMissing[#](https://pnpm.io/10.x/settings#peerdependencyrulesignoremissing)

pnpm will not print warnings about missing peer dependencies from this list.

For instance, with the following configuration, pnpm will not print warnings if a dependency needs react but react is not installed:

```
peerDependencyRules:
  ignoreMissing:
  - react

```

Package name patterns may also be used:

```
peerDependencyRules:
  ignoreMissing:
  - "@babel/*"
  - "@eslint/*"

```

#### peerDependencyRules.allowedVersions[#](https://pnpm.io/10.x/settings#peerdependencyrulesallowedversions)

Unmet peer dependency warnings will not be printed for peer dependencies of the specified range.

For instance, if you have some dependencies that need react@16 but you know that they work fine with react@17, then you may use the following configuration:

```
peerDependencyRules:
  allowedVersions:
    react: "17"

```

This will tell pnpm that any dependency that has react in its peer dependencies should allow react v17 to be installed.

It is also possible to suppress the warnings only for peer dependencies of specific packages. For instance, with the following configuration react v17 will be only allowed when it is in the peer dependencies of the button v2 package or in the dependencies of any card package:

```
peerDependencyRules:
  allowedVersions:
    "button@2>react": "17",
    "card>react": "17"

```

#### peerDependencyRules.allowAny[#](https://pnpm.io/10.x/settings#peerdependencyrulesallowany)

allowAny is an array of package name patterns, any peer dependency matching the pattern will be resolved from any version, regardless of the range specified in peerDependencies. For instance:

```
peerDependencyRules:
  allowAny:
  - "@babel/*"
  - "eslint"

```

The above setting will mute any warnings about peer dependency version mismatches related to @babel/ packages or eslint.

## CLI Settings[#](https://pnpm.io/10.x/settings#cli-settings)

### [no-]color[#](https://pnpm.io/10.x/settings#no-color)

- Default: auto
- Type: auto, always, never

Controls colors in the output.

- auto - output uses colors when the standard output is a terminal or TTY.
- always - ignore the difference between terminals and pipes. You’ll rarely want this; in most scenarios, if you want color codes in your redirected output, you can instead pass a --color flag to the pnpm command to force it to use color codes. The default setting is almost always what you’ll want.
- never - turns off colors. This is the setting used by --no-color.

### loglevel[#](https://pnpm.io/10.x/settings#loglevel)

- Default: info
- Type: debug, info, warn, error

Any logs at or higher than the given level will be shown. You can instead pass --silent to turn off all output logs.

### useBetaCli[#](https://pnpm.io/10.x/settings#usebetacli)

- Default: false
- Type: Boolean

Experimental option that enables beta features of the CLI. This means that you may get some changes to the CLI functionality that are breaking changes, or potentially bugs.

### recursiveInstall[#](https://pnpm.io/10.x/settings#recursiveinstall)

- Default: true
- Type: Boolean

If this is enabled, the primary behaviour of pnpm install becomes that of pnpm install -r, meaning the install is performed on all workspace or subdirectory packages.

Else, pnpm install will exclusively build the package in the current directory.

### engineStrict[#](https://pnpm.io/10.x/settings#enginestrict)

- Default: false
- Type: Boolean

If this is enabled, pnpm will not install any package that claims to not be compatible with the current Node version.

Regardless of this configuration, installation will always fail if a project (not a dependency) specifies an incompatible version in its engines field.

### npmPath[#](https://pnpm.io/10.x/settings#npmpath)

- Type: path

The location of the npm binary that pnpm uses for some actions, like publishing.

### packageManagerStrict[#](https://pnpm.io/10.x/settings#packagemanagerstrict)

- Default: true
- Type: Boolean

If this setting is disabled, pnpm will not fail if a different package manager is specified in the packageManager field of package.json. When enabled, only the package name is checked (since pnpm v9.2.0), so you can still run any version of pnpm regardless of the version specified in the packageManager field.

Alternatively, you can disable this setting by setting the COREPACK_ENABLE_STRICT environment variable to 0.

### packageManagerStrictVersion[#](https://pnpm.io/10.x/settings#packagemanagerstrictversion)

- Default: false
- Type: Boolean

When enabled, pnpm will fail if its version doesn't exactly match the version specified in the packageManager field of package.json.

### managePackageManagerVersions[#](https://pnpm.io/10.x/settings#managepackagemanagerversions)

- Default: true
- Type: Boolean

When enabled, pnpm will automatically download and run the version of pnpm specified in the packageManager field of package.json. This is the same field used by Corepack. Example:

```
{
  "packageManager": "pnpm@9.3.0"
}

```

## Build Settings[#](https://pnpm.io/10.x/settings#build-settings)

### ignoreScripts[#](https://pnpm.io/10.x/settings#ignorescripts)

- Default: false
- Type: Boolean

Do not execute any scripts defined in the project package.json and its dependencies.

Note

This flag does not prevent the execution of [.pnpmfile.cjs](https://pnpm.io/10.x/pnpmfile)

### ignoreDepScripts[#](https://pnpm.io/10.x/settings#ignoredepscripts)

- Default: false
- Type: Boolean

Do not execute any scripts of the installed packages. Scripts of the projects are executed.

Note

Since v10, pnpm doesn't run the lifecycle scripts of dependencies unless they are listed in [onlyBuiltDependencies](https://pnpm.io/10.x/settings#onlybuiltdependencies).

### childConcurrency[#](https://pnpm.io/10.x/settings#childconcurrency)

- Default: 5
- Type: Number

The maximum number of child processes to allocate simultaneously to build node_modules.

### sideEffectsCache[#](https://pnpm.io/10.x/settings#sideeffectscache)

- Default: true
- Type: Boolean

Use and cache the results of (pre/post)install hooks.

When a pre/post install script modify the contents of a package (e.g. build output), pnpm saves the modified package in the global store. On future installs on the same machine, pnpm reuses this cached, prebuilt version—making installs significantly faster.

Note

You may want to disable this setting if:

- The install scripts modify files outside the package directory (pnpm cannot track or cache these changes).
- The scripts perform side effects that are unrelated to building the package.

### sideEffectsCacheReadonly[#](https://pnpm.io/10.x/settings#sideeffectscachereadonly)

- Default: false
- Type: Boolean

Only use the side effects cache if present, do not create it for new packages.

### unsafePerm[#](https://pnpm.io/10.x/settings#unsafeperm)

- Default: false IF running as root, ELSE true
- Type: Boolean

Set to true to enable UID/GID switching when running package scripts. If set explicitly to false, then installing as a non-root user will fail.

### nodeOptions[#](https://pnpm.io/10.x/settings#nodeoptions)

- Default: NULL
- Type: String

Options to pass through to Node.js via the NODE_OPTIONS environment variable. This does not impact how pnpm itself is executed but it does impact how lifecycle scripts are called.

To preserve existing NODE_OPTIONS you can reference the existing environment variable using ${NODE_OPTIONS} in your configuration:

```
nodeOptions: "${NODE_OPTIONS:- } --experimental-vm-modules"

```

### verifyDepsBeforeRun[#](https://pnpm.io/10.x/settings#verifydepsbeforerun)

- Default: false
- Type: install, warn, error, prompt, false

This setting allows the checking of the state of dependencies before running scripts. The check runs on pnpm run and pnpm exec commands. The following values are supported:

- install - Automatically runs install if node_modules is not up to date.
- warn - Prints a warning if node_modules is not up to date.
- prompt - Prompts the user for permission to run install if node_modules is not up to date.
- error - Throws an error if node_modules is not up to date.
- false - Disables dependency checks.

### strictDepBuilds[#](https://pnpm.io/10.x/settings#strictdepbuilds)

Added in: v10.3.0

- Default: false
- Type: Boolean

When strictDepBuilds is enabled, the installation will exit with a non-zero exit code if any dependencies have unreviewed build scripts (aka postinstall scripts).

### allowBuilds[#](https://pnpm.io/10.x/settings#allowbuilds)

Added in: v10.26.0

A map of package matchers to explicitly allow (true) or disallow (false) script execution. This field replaces onlyBuiltDependencies and ignoredBuiltDependencies (which are also deprecated by this new setting), providing a single source of truth.

```
allowBuilds:
  esbuild: true
  core-js: false
  nx@21.6.4 || 21.6.5: true

```

Default behavior: Packages not listed in allowBuilds are disallowed by default and a warning is printed. If [strictDepBuilds](https://pnpm.io/10.x/settings#strictdepbuilds) is set to true, an error will be printed instead.

### neverBuiltDependencies[#](https://pnpm.io/10.x/settings#neverbuiltdependencies)

A list of package names that are NOT allowed to execute "preinstall", "install", and/or "postinstall" scripts during installation.

Be careful when using neverBuiltDependencies without onlyBuiltDependencies because it implies all other dependencies are allowed.

An example of the neverBuiltDependencies field:

```
neverBuiltDependencies:
- fsevents
- level

```

### onlyBuiltDependencies[#](https://pnpm.io/10.x/settings#onlybuiltdependencies)

A list of package names that are allowed to execute "preinstall", "install", and/or "postinstall" scripts during installation. Only the packages listed in this array will be able to run those lifecycle scripts. If onlyBuiltDependenciesFile and neverBuiltDependencies are omitted, this configuration option will default to blocking all install scripts.

Example:

```
onlyBuiltDependencies:
- fsevents

```

Added in: v10.19.0

You may restrict allowances to specific versions (and lists of versions using a disjunction with ||). When versions are specified, only those versions of the package may run lifecycle scripts:

```
onlyBuiltDependencies:
- nx@21.6.4 || 21.6.5
- esbuild@0.25.1

```

### onlyBuiltDependenciesFile[#](https://pnpm.io/10.x/settings#onlybuiltdependenciesfile)

This configuration option allows users to specify a JSON file that lists the only packages permitted to run installation scripts during the pnpm install process. By using this, you can enhance security or ensure that only specific dependencies execute scripts during installation.

Example:

```
configDependencies:
  '@pnpm/trusted-deps': 0.1.0+sha512-IERT0uXPBnSZGsCmoSuPzYNWhXWWnKkuc9q78KzLdmDWJhnrmvc7N4qaHJmaNKIusdCH2riO3iE34Osohj6n8w==
onlyBuiltDependenciesFile: node_modules/.pnpm-config/@pnpm/trusted-deps/allow.json

```

The JSON file itself should contain an array of package names:

node_modules/.pnpm-config/@pnpm/trusted-deps/allow.json

```
[
  "@airbnb/node-memwatch",
  "@apollo/protobufjs",
  ...
]

```

### ignoredBuiltDependencies[#](https://pnpm.io/10.x/settings#ignoredbuiltdependencies)

Added in: v10.1.0

A list of package names that are NOT allowed to execute "preinstall", "install", and/or "postinstall" scripts during installation and will not warn or ask to be executed.

This is useful when you want to hide the warning because you know the lifecycle scripts are not needed.

Example:

```
ignoredBuiltDependencies:
- fsevents
- sharp

```

### dangerouslyAllowAllBuilds[#](https://pnpm.io/10.x/settings#dangerouslyallowallbuilds)

Added in: v10.9.0

- Default: false
- Type: Boolean

If set to true, all build scripts (e.g. preinstall, install, postinstall) from dependencies will run automatically, without requiring approval.

Warning

This setting allows all dependencies—including transitive ones—to run install scripts, both now and in the future. Even if your current dependency graph appears safe:

- Future updates may introduce new, untrusted dependencies.
- Existing packages may add scripts in later versions.
- Packages can be hijacked or compromised and begin executing malicious code.

For maximum safety, only enable this if you’re fully aware of the risks and trust the entire ecosystem you’re pulling from. It’s recommended to review and allow builds explicitly.

## Node.js Settings[#](https://pnpm.io/10.x/settings#nodejs-settings)

### useNodeVersion[#](https://pnpm.io/10.x/settings#usenodeversion)

- Default: undefined
- Type: semver

Specifies which exact Node.js version should be used for the project's runtime. pnpm will automatically install the specified version of Node.js and use it for running pnpm run commands or the pnpm node command.

This may be used instead of .nvmrc and nvm. Instead of the following .nvmrc file:

```
16.16.0

```

Use this pnpm-workspace.yaml file:

```
useNodeVersion: 16.16.0

```

This setting works only in a pnpm-workspace.yaml file that is in the root of your workspace. If you need to specify a custom Node.js for a project in the workspace, use the [executionEnv.nodeVersion](https://pnpm.io/10.x/settings#executionenvnodeversion) field of package.json instead.

### nodeVersion[#](https://pnpm.io/10.x/settings#nodeversion)

- Default: the value returned by node -v, without the v prefix
- Type: exact semver version (not a range)

The Node.js version to use when checking a package's engines setting.

If you want to prevent contributors of your project from adding new incompatible dependencies, use nodeVersion and engineStrict in a pnpm-workspace.yaml file at the root of the project:

```
nodeVersion: 12.22.0
engineStrict: true

```

This way, even if someone is using Node.js v16, they will not be able to install a new dependency that doesn't support Node.js v12.22.0.

### node-mirror[#](https://pnpm.io/10.x/settings#node-mirror)

- Default: https://nodejs.org/download/<releaseDir>/
- Type: URL

Sets the base URL for downloading Node.js. The <releaseDir> portion of this setting can be any directory from https://nodejs.org/download: release, rc, nightly, v8-canary, etc.

Here is how pnpm may be configured to download Node.js from Node.js mirror in China:

```
node-mirror:release=https://npmmirror.com/mirrors/node/
node-mirror:rc=https://npmmirror.com/mirrors/node-rc/
node-mirror:nightly=https://npmmirror.com/mirrors/node-nightly/

```

### executionEnv.nodeVersion[#](https://pnpm.io/10.x/settings#executionenvnodeversion)

Specifies which exact Node.js version should be used for the project's runtime. pnpm will automatically install the specified version of Node.js and use it for running pnpm run commands or the pnpm node command.

For example:

```
executionEnv:
  nodeVersion: 16.16.0

```

## Other Settings[#](https://pnpm.io/10.x/settings#other-settings)

### savePrefix[#](https://pnpm.io/10.x/settings#saveprefix)

- Default: '^'
- Type: '^', '~', ''

Configure how versions of packages installed to a package.json file get prefixed.

For example, if a package has version 1.2.3, by default its version is set to ^1.2.3 which allows minor upgrades for that package, but after pnpm config set save-prefix='~' it would be set to ~1.2.3 which only allows patch upgrades.

This setting is ignored when the added package has a range specified. For instance, pnpm add foo@2 will set the version of foo in package.json to 2, regardless of the value of savePrefix.

### tag[#](https://pnpm.io/10.x/settings#tag)

- Default: latest
- Type: String

If you pnpm add a package and you don't provide a specific version, then it will install the package at the version registered under the tag from this setting.

This also sets the tag that is added to the package@version specified by the pnpm tag command if no explicit tag is given.

### globalDir[#](https://pnpm.io/10.x/settings#globaldir)

- Default:

- If the $XDG_DATA_HOME env variable is set, then $XDG_DATA_HOME/pnpm/global
- On Windows: ~/AppData/Local/pnpm/global
- On macOS: ~/Library/pnpm/global
- On Linux: ~/.local/share/pnpm/global

- Type: path

Specify a custom directory to store global packages.

### globalBinDir[#](https://pnpm.io/10.x/settings#globalbindir)

- Default:

- If the $XDG_DATA_HOME env variable is set, then $XDG_DATA_HOME/pnpm
- On Windows: ~/AppData/Local/pnpm
- On macOS: ~/Library/pnpm
- On Linux: ~/.local/share/pnpm

- Type: path

Allows to set the target directory for the bin files of globally installed packages.

### stateDir[#](https://pnpm.io/10.x/settings#statedir)

- Default:

- If the $XDG_STATE_HOME env variable is set, then $XDG_STATE_HOME/pnpm
- On Windows: ~/AppData/Local/pnpm-state
- On macOS: ~/.pnpm-state
- On Linux: ~/.local/state/pnpm

- Type: path

The directory where pnpm creates the pnpm-state.json file that is currently used only by the update checker.

### cacheDir[#](https://pnpm.io/10.x/settings#cachedir)

- Default:

- If the $XDG_CACHE_HOME env variable is set, then $XDG_CACHE_HOME/pnpm
- On Windows: ~/AppData/Local/pnpm-cache
- On macOS: ~/Library/Caches/pnpm
- On Linux: ~/.cache/pnpm

- Type: path

The location of the cache (package metadata, dlx cache, and some install verification results).

Like the store, the cache directory is intended to be shared only between mutually trusted users, jobs, and processes. If you configure or restore a shared cacheDir, protect it with filesystem permissions so untrusted users cannot write to it.

### useStderr[#](https://pnpm.io/10.x/settings#usestderr)

- Default: false
- Type: Boolean

When true, all the output is written to stderr.

### updateNotifier[#](https://pnpm.io/10.x/settings#updatenotifier)

- Default: true
- Type: Boolean

Set to false to suppress the update notification when using an older version of pnpm than the latest.

### preferSymlinkedExecutables[#](https://pnpm.io/10.x/settings#prefersymlinkedexecutables)

- Default: true, when node-linker is set to hoisted and the system is POSIX
- Type: Boolean

Create symlinks to executables in node_modules/.bin instead of command shims. This setting is ignored on Windows, where only command shims work.

### ignoreCompatibilityDb[#](https://pnpm.io/10.x/settings#ignorecompatibilitydb)

- Default: false
- Type: Boolean

During installation the dependencies of some packages are automatically patched. If you want to disable this, set this config to true.

The patches are applied from Yarn's [@yarnpkg/extensions](https://github.com/yarnpkg/berry/blob/master/packages/yarnpkg-extensions/sources/index.ts) package.

### resolutionMode[#](https://pnpm.io/10.x/settings#resolutionmode)

- Default: highest (was lowest-direct from v8.0.0 to v8.6.12)
- Type: highest, time-based, lowest-direct

When resolutionMode is set to time-based, dependencies will be resolved the following way:

- Direct dependencies will be resolved to their lowest versions. So if there is foo@^1.1.0 in the dependencies, then 1.1.0 will be installed.
- Subdependencies will be resolved from versions that were published before the last direct dependency was published.

With this resolution mode installations with warm cache are faster. It also reduces the chance of subdependency hijacking as subdependencies will be updated only if direct dependencies are updated.

This resolution mode works only with npm's [full metadata](https://github.com/npm/registry/blob/master/docs/responses/package-metadata.md#full-metadata-format). So it is slower in some scenarios. However, if you use [Verdaccio](https://verdaccio.org/) v5.15.1 or newer, you may set the registrySupportsTimeField setting to true, and it will be really fast.

When resolutionMode is set to lowest-direct, direct dependencies will be resolved to their lowest versions.

### registrySupportsTimeField[#](https://pnpm.io/10.x/settings#registrysupportstimefield)

- Default: false
- Type: Boolean

Set this to true if the registry that you are using returns the "time" field in the abbreviated metadata. As of now, only [Verdaccio](https://verdaccio.org/) from v5.15.1 supports this.

### extendNodePath[#](https://pnpm.io/10.x/settings#extendnodepath)

- Default: true
- Type: Boolean

When false, the NODE_PATH environment variable is not set in the command shims.

### deployAllFiles[#](https://pnpm.io/10.x/settings#deployallfiles)

- Default: false
- Type: Boolean

When deploying a package or installing a local package, all files of the package are copied. By default, if the package has a "files" field in the package.json, then only the listed files and directories are copied.

### dedupeDirectDeps[#](https://pnpm.io/10.x/settings#dedupedirectdeps)

- Default: false
- Type: Boolean

When set to true, dependencies that are already symlinked to the root node_modules directory of the workspace will not be symlinked to subproject node_modules directories.

### optimisticRepeatInstall[#](https://pnpm.io/10.x/settings#optimisticrepeatinstall)

Added in: v10.1.0

- Default: false
- Type: Boolean

When enabled, a fast check will be performed before proceeding to installation. This way a repeat install or an install on a project with everything up-to-date becomes a lot faster.

### requiredScripts[#](https://pnpm.io/10.x/settings#requiredscripts)

Scripts listed in this array will be required in each project of the workspace. Otherwise, pnpm -r run <script name> will fail.

```
requiredScripts:
- build

```

### enablePrePostScripts[#](https://pnpm.io/10.x/settings#enableprepostscripts)

- Default: true
- Type: Boolean

When true, pnpm will run any pre/post scripts automatically. So running pnpm foo will be like running pnpm prefoo && pnpm foo && pnpm postfoo.

### scriptShell[#](https://pnpm.io/10.x/settings#scriptshell)

- Default: null
- Type: path

The shell to use for scripts run with the pnpm run command.

For instance, to force usage of Git Bash on Windows:

```
pnpm config set scriptShell "C:\\Program Files\\git\\bin\\bash.exe"

```

### shellEmulator[#](https://pnpm.io/10.x/settings#shellemulator)

- Default: false
- Type: Boolean

When true, pnpm will use a JavaScript implementation of a [bash-like shell](https://www.npmjs.com/package/@yarnpkg/shell) to execute scripts.

This option simplifies cross-platform scripting. For instance, by default, the next script will fail on non-POSIX-compliant systems:

```
"scripts": {
  "test": "NODE_ENV=test node test.js"
}

```

But if the shellEmulator setting is set to true, it will work on all platforms.

Note

Node.js 22 or higher supports running scripts without pnpm's assistance. For the example above, you can run the test script with node --run test. However, the shellEmulator option has no effect on this. Scripts that depend on POSIX features are required to be run pnpm run instead of node --run to work in non-POSIX-compliant environments.

### catalogMode[#](https://pnpm.io/10.x/settings#catalogmode)

Added in: v10.12.1

- Default: manual
- Type: manual, strict, prefer

Controls if and how dependencies are added to the default catalog, when running pnpm add. There are three modes:

- strict - only allows dependency versions from the catalog. Adding a dependency outside the catalog's version range will cause an error.
- prefer - prefers catalog versions, but will fall back to direct dependencies if no compatible version is found.
- manual (default) - does not automatically add dependencies to the catalog.

### ci[#](https://pnpm.io/10.x/settings#ci)

Added in: v10.12.1

- Default: true (when the environment is detected as CI)
- Type: Boolean

This setting explicitly tells pnpm whether the current environment is a CI (Continuous Integration) environment.

### cleanupUnusedCatalogs[#](https://pnpm.io/10.x/settings#cleanupunusedcatalogs)

Added in: v10.15.0

- Default: false
- Type: Boolean

When set to true, pnpm will remove unused catalog entries during installation.
