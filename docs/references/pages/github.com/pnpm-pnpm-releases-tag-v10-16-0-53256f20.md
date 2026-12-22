---
url: "https://github.com/pnpm/pnpm/releases/tag/v10.16.0"
title: "Release pnpm 10.16 · pnpm/pnpm"
site: "GitHub"
captured: "2026-12-22T20:21:44Z"
via: "live"
sha256: "de20d532f6044e254ef10382e82cbb35186d5e94faba23d926042972c37dd615"
wayback: "https://web.archive.org/web/20261022225553/https://github.com/pnpm/pnpm/releases/tag/v10.16.0"
cited_in:
  - "docs/research/hardening.md"
---

# Release pnpm 10.16 · pnpm/pnpm

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://github.com/pnpm/pnpm/releases/tag/v10.16.0>
> Snapshot: <https://web.archive.org/web/20261022225553/https://github.com/pnpm/pnpm/releases/tag/v10.16.0>

## Repository navigation

# pnpm 10.16

[github-actions](https://github.com/apps/github-actions) released this  12 Sep 13:29

· [6329 commits](https://github.com/pnpm/pnpm/compare/v10.16.0...main) to main since this release

[v10.16.0](https://github.com/pnpm/pnpm/tree/v10.16.0)

This tag was signed with the committer’s verified signature.

https://github.com/zkochan  [zkochan](https://github.com/zkochan) Zoltan Kochan

GPG key ID: 649E4D4AF74E7DEC

Verified

[Learn about vigilant mode](https://docs.github.com/github/authenticating-to-github/displaying-verification-statuses-for-all-of-your-commits).

[a3c1498](https://github.com/pnpm/pnpm/commit/a3c1498403a8ed5f1eaf6476c36e879b7df6ce78)

This commit was signed with the committer’s verified signature.

https://github.com/zkochan  [zkochan](https://github.com/zkochan) Zoltan Kochan

GPG key ID: 649E4D4AF74E7DEC

Verified

[Learn about vigilant mode](https://docs.github.com/github/authenticating-to-github/displaying-verification-statuses-for-all-of-your-commits).

## Minor Changes

-

There have been several incidents recently where popular packages were successfully attacked. To reduce the risk of installing a compromised version, we are introducing a new setting that delays the installation of newly released dependencies. In most cases, such attacks are discovered quickly and the malicious versions are removed from the registry within an hour.

The new setting is called minimumReleaseAge. It specifies the number of minutes that must pass after a version is published before pnpm will install it. For example, setting minimumReleaseAge: 1440 ensures that only packages released at least one day ago can be installed.

If you set minimumReleaseAge but need to disable this restriction for certain dependencies, you can list them under the minimumReleaseAgeExclude setting. For instance, with the following configuration pnpm will always install the latest version of webpack, regardless of its release time:

```
minimumReleaseAgeExclude:
  - webpack
```

Related issue: [#9921](https://github.com/pnpm/pnpm/issues/9921).

-

Added support for finders [#9946](https://github.com/pnpm/pnpm/pull/9946).

In the past, pnpm list and pnpm why could only search for dependencies by name (and optionally version). For example:

```
pnpm why minimist

```

prints the chain of dependencies to any installed instance of minimist:

```
verdaccio 5.20.1
├─┬ handlebars 4.7.7
│ └── minimist 1.2.8
└─┬ mv 2.1.1
  └─┬ mkdirp 0.5.6
    └── minimist 1.2.8

```

What if we want to search by other properties of a dependency, not just its name? For instance, find all packages that have react@17 in their peer dependencies?

This is now possible with "finder functions". Finder functions can be declared in .pnpmfile.cjs and invoked with the --find-by=<function name> flag when running pnpm list or pnpm why.

Let's say we want to find any dependencies that have React 17 in peer dependencies. We can add this finder to our .pnpmfile.cjs:

```
module.exports = {
  finders: {
    react17: (ctx) => {
      return ctx.readManifest().peerDependencies?.react === "^17.0.0";
    },
  },
};
```

Now we can use this finder function by running:

```
pnpm why --find-by=react17

```

pnpm will find all dependencies that have this React in peer dependencies and print their exact locations in the dependency graph.

```
@apollo/client 4.0.4
├── @graphql-typed-document-node/core 3.2.0
└── graphql-tag 2.12.6

```

It is also possible to print out some additional information in the output by returning a string from the finder. For example, with the following finder:

```
module.exports = {
  finders: {
    react17: (ctx) => {
      const manifest = ctx.readManifest();
      if (manifest.peerDependencies?.react === "^17.0.0") {
        return `license: ${manifest.license}`;
      }
      return false;
    },
  },
};
```

Every matched package will also print out the license from its package.json:

```
@apollo/client 4.0.4
├── @graphql-typed-document-node/core 3.2.0
│   license: MIT
└── graphql-tag 2.12.6
    license: MIT

```

## Patch Changes

- Fix deprecation warning printed when executing pnpm with Node.js 24 [#9529](https://github.com/pnpm/pnpm/issues/9529).
- Throw an error if nodeVersion is not set to an exact semver version [#9934](https://github.com/pnpm/pnpm/issues/9934).
- pnpm publish should be able to publish a .tar.gz file [#9927](https://github.com/pnpm/pnpm/pull/9927).
- Canceling a running process with Ctrl-C should make pnpm run return a non-zero exit code [#9626](https://github.com/pnpm/pnpm/issues/9626).

## Platinum Sponsors

|  https://bit.dev/?utm_source=pnpm&utm_medium=release_notes

## Gold Sponsors

|  https://discord.com/?utm_source=pnpm&utm_medium=release_notes   |  https://coderabbit.ai/?utm_source=pnpm&utm_medium=release_notes   |  https://workleap.com/?utm_source=pnpm&utm_medium=release_notes

|  https://stackblitz.com/?utm_source=pnpm&utm_medium=release_notes   |  https://vite.dev/?utm_source=pnpm&utm_medium=release_notes

Assets 10

Loading

70 people reacted
