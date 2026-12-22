---
url: "https://pnpm.io/configuring"
title: "Configuring | pnpm"
site: "pnpm"
captured: "2026-12-22T20:21:43Z"
via: "live"
sha256: "eb407e60717adfdbfd488161e349119f3fb6776e4907be70d184adf03f725093"
wayback: "https://web.archive.org/web/20261215103736/https://pnpm.io/configuring"
cited_in:
  - "docs/research/hardening.md"
---

# Configuring | pnpm

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://pnpm.io/configuring>
> Snapshot: <https://web.archive.org/web/20261215103736/https://pnpm.io/configuring>

# Configuring

pnpm settings are divided into two categories:

- Authentication and certificate settings are stored in INI files. These contain sensitive credentials and should not be committed to your repository. See [Authentication Settings](https://pnpm.io/npmrc#auth-file-locations) for details.
- All other settings are stored in YAML files: the project pnpm-workspace.yaml and the global config.yaml. Some settings are project-only and are ignored in the global config.yaml (see [Global configuration](https://pnpm.io/configuring#global-configuration)).

pnpm does not read settings from the pnpm field of package.json. A setting found there is ignored with a warning. Define it in pnpm-workspace.yaml.

## Local project configuration[#](https://pnpm.io/configuring#local-project-configuration)

Project-level settings go in pnpm-workspace.yaml:

pnpm-workspace.yaml

```
nodeVersion: "22.22.3"
saveExact: true

```

pnpm-workspace.yaml can delegate settings to other files and to config dependencies. See [Splitting Settings Across Files](https://pnpm.io/config-includes).

## Global configuration[#](https://pnpm.io/configuring#global-configuration)

The global YAML config file (config.yaml) is located at one of the following paths:

- If $PNPM_CONFIG_HOME is non-empty, then $PNPM_CONFIG_HOME/config.yaml
- Otherwise, if the $XDG_CONFIG_HOME env variable is set, then $XDG_CONFIG_HOME/pnpm/config.yaml
- On Windows: %LOCALAPPDATA%\pnpm\config\config.yaml
- On macOS: ~/Library/Preferences/pnpm/config.yaml
- On Linux: ~/.config/pnpm/config.yaml

PNPM_CONFIG_HOME selects the directory containing config.yaml and auth.ini. pnpm uses it directly, without appending pnpm. An empty value uses the default locations above. This also controls where global configuration commands, pnpm login, and pnpm logout write.

Not every setting may be set in the global config.yaml. Settings that apply to the whole machine, such as storeDir, cacheDir, packageImportMethod, minimumReleaseAge, and network settings, may be set there. Settings that define the structure of a project's node_modules or workspace, such as nodeLinker, hoistPattern, publicHoistPattern, shamefullyHoist, or linkWorkspacePackages, are project-only: they have to be set in pnpm-workspace.yaml, so that the project installs the same way on every machine. Registry routes may be set globally, but the server descriptions serverType and supportsTimeField are read only from pnpm-workspace.yaml (see [Registries](https://pnpm.io/registries#where-the-setting-may-live)).

pnpm config set --global refuses project-only settings with ERR_PNPM_CONFIG_SET_UNSUPPORTED_YAML_CONFIG_KEY. If they are written to config.yaml by hand, pnpm prints a warning that names them and ignores them.

To share project-only settings across several projects, publish them as a [config dependency](https://pnpm.io/config-dependencies) and add it to each project.

### Settings for global packages[#](https://pnpm.io/configuring#settings-for-global-packages)

Settings under globalPackagesConfig apply only to the commands that act on [global packages](https://pnpm.io/global-packages), such as pnpm add -g, pnpm update -g, and pnpm approve-builds -g. For those commands they override the rest of config.yaml. Environment variables and command-line options override them. globalPackagesConfig may also hold settings that are otherwise project-only, such as [permissions](https://pnpm.io/settings/build#permissions):

config.yaml

```
trustPolicy: no-downgrade
globalPackagesConfig:
  trustPolicyExclude:
    - vercel
  permissions:
    esbuild:
      build: true

```

catalog, catalogs, overrides, packageExtensions, and patchedDependencies are not supported under globalPackagesConfig. pnpm ignores them with a warning.

globalPackagesConfig.skills.dirs controls where approved global agent skills are linked. Paths are relative to the home directory and must stay inside it. See [skills.dirs](https://pnpm.io/settings/build#skillsdirs).

pnpm login saves registry tokens in this config.yaml. Other global auth and certificate settings go in auth.ini in the same directory. See [Auth file locations](https://pnpm.io/npmrc#auth-file-locations).

## Environment variables[#](https://pnpm.io/configuring#environment-variables)

Environment variables whose names start with pnpm_config_ (or PNPM_CONFIG_) are loaded into configuration. These override settings from pnpm-workspace.yaml but not CLI arguments.

If a setting is set under both spellings, such as pnpm_config_registry and PNPM_CONFIG_REGISTRY, the variable that comes later in the environment wins, as in npm. An empty variable counts as unset, except for settings where an empty value has a meaning, such as savePrefix.

Warning

pnpm does not read npm_config_* environment variables. Use pnpm_config_* environment variables instead (e.g., pnpm_config_registry instead of npm_config_registry). The exceptions are:

- NPM_CONFIG_WORKSPACE_DIR, which sets the workspace directory.
- npm_config_userconfig, which points to a user .npmrc for auth settings.
- URL-scoped credentials such as npm_config_//registry.example.com/:_authToken.

For example:

```
pnpm_config_save_exact=true pnpm add foo

```

If you need pnpm to work across multiple hard drives or filesystems, read [the FAQ](https://pnpm.io/faq#does-pnpm-work-across-multiple-drives-or-filesystems).

See the [config command](https://pnpm.io/cli/config) for more information on managing configuration.
