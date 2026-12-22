---
url: "https://pnpm.io/10.x/cli/config"
title: "pnpm config | pnpm"
site: "pnpm"
captured: "2026-12-22T20:21:37Z"
via: "live"
sha256: "1f0b71b5fcdfb25580777979a2b4be320055b061d435444d1cf7968d3aa4e414"
wayback: "https://web.archive.org/web/20260716232854/https://pnpm.io/10.x/cli/config"
cited_in:
  - "docs/research/hardening.md"
---

# pnpm config | pnpm

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://pnpm.io/10.x/cli/config>
> Snapshot: <https://web.archive.org/web/20260716232854/https://pnpm.io/10.x/cli/config>

# pnpm config

Aliases: c

Manage the configuration files.

The configuration files are in INI (the global) and YAML (the local) formats.

The local configuration file is located in the root of the project and is named pnpm-workspace.yaml.

The global configuration file is located at one of the following locations:

- If the $XDG_CONFIG_HOME env variable is set, then $XDG_CONFIG_HOME/pnpm/rc
- On Windows: ~/AppData/Local/pnpm/config/rc
- On macOS: ~/Library/Preferences/pnpm/rc
- On Linux: ~/.config/pnpm/rc

You can also retrieve the path to your global config file by running (added in v10.21.0):

```
pnpm config get globalconfig

```

## Commands[#](https://pnpm.io/10.x/cli/config#commands)

### set <key> <value>[#](https://pnpm.io/10.x/cli/config#set-key-value)

Set the config key to the value provided.

Without the --json flag, it parses the value as plain string:

```
pnpm config set --location=project nodeVersion 22.0.0

```

With the --json flag, it parses the value as JSON:

```
pnpm config set --location=project --json nodeVersion '"22.0.0"'

```

The --json flag also allows pnpm config set to create arrays and objects:

```
pnpm config set --location=project --json onlyBuiltDependencies '["react", "react-dom"]'
pnpm config set --location=project --json catalog '{ "react": "19" }'

```

The set command does not accept a property path.

### get <key>[#](https://pnpm.io/10.x/cli/config#get-key)

Print the config value for the provided key.

The key can be a simple key:

```
pnpm config get nodeVersion
pnpm config get --json nodeVersion
pnpm config get --json packageExtensions
pnpm config get --json onlyBuiltDependencies
pnpm config get --json catalog

```

It can also be a property path:

```
pnpm config get 'packageExtensions["@babel/parser"].peerDependencies["@babel/types"]'
pnpm config get --json 'packageExtensions["@babel/parser"].peerDependencies["@babel/types"]'
pnpm config get 'onlyBuiltDependencies[0]'
pnpm config get --json 'onlyBuiltDependencies[0]'
pnpm config get catalog.react
pnpm config get --json catalog.react

```

The syntax of the property path emulates JavaScript property paths.

### delete <key>[#](https://pnpm.io/10.x/cli/config#delete-key)

Remove the config key from the config file.

### list[#](https://pnpm.io/10.x/cli/config#list)

Show all the config settings.

## Options[#](https://pnpm.io/10.x/cli/config#options)

### --global, -g[#](https://pnpm.io/10.x/cli/config#--global--g)

Set the configuration in the global config file.

### --location[#](https://pnpm.io/10.x/cli/config#--location)

By default, --location is set to global.

When set to project, the .npmrc file at the nearest package.json will be used. If no .npmrc file is present in the directory, the setting will be written to a pnpm-workspace.yaml file.

When set to global, the performance is the same as setting the --global option.

### --json[#](https://pnpm.io/10.x/cli/config#--json)

Make get and list show all the config settings in JSON format and make set parse the value as JSON.
