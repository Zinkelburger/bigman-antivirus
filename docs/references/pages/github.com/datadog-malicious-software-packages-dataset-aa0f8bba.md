---
url: "https://github.com/DataDog/malicious-software-packages-dataset"
title: "GitHub - DataDog/malicious-software-packages-dataset: An open-source dataset of malicious software packages found in the wild."
site: "GitHub"
captured: "2026-12-22T07:59:22Z"
via: "live"
sha256: "16637608dc8ec1f175852f2abc2510ec2f1908c65900ec318cafe645a75ca464"
wayback: "https://web.archive.org/web/20261023012629/https://github.com/DataDog/malicious-software-packages-dataset"
cited_in:
  - "docs/research/open-source-projects.md"
---

# GitHub - DataDog/malicious-software-packages-dataset: An open-source dataset of malicious software packages found in the wild.

> Archived copy of a third-party page, kept so Bigman's findings survive if the original goes away. Copyright stays with the original publisher; cite the original URL.
>
> Original: <https://github.com/DataDog/malicious-software-packages-dataset>
> Snapshot: <https://web.archive.org/web/20261023012629/https://github.com/DataDog/malicious-software-packages-dataset>

# Malicious Software Packages Dataset

https://github.com/DataDog/malicious-software-packages-dataset#malicious-software-packages-dataset

https://github.com/DataDog/malicious-software-packages-dataset/blob/main/image.png

This repository is an open-source dataset of 29847 malicious software packages (and counting) identified by Datadog, as part of our security research efforts in software supply-chain security. Most of the malicious packages have been identified by [GuardDog](https://github.com/DataDog/guarddog).

Current ecosystems:

- npm
- PyPI
- IDE extensions
- AI Skills

## Usage

https://github.com/DataDog/malicious-software-packages-dataset#usage

Malicious samples are available under the [samples/](https://github.com/DataDog/malicious-software-packages-dataset/blob/main/samples) folder and compressed as an encrypted ZIP file with the password infected. The date indicated as part of the file name is the discovery date, not necessarily the package publication date.

You can use the script [extract.sh](https://github.com/DataDog/malicious-software-packages-dataset/blob/main/scripts/extract.sh) to automatically extract selected samples in order to perform local analysis on them. Alternatively, you can extract a single sample using:

```
$ unzip -o -P infected samples/pypi/malicious_intent/pydefender/1.0.0/2023-03-20-pydefender-v1.0.0.zip -d /tmp/
Archive:  samples/pypi/malicious_intent/pydefender/1.0.0/2023-03-20-pydefender-v1.0.0.zip
   creating: /tmp/2023-03-20-pydefender-v1.0.0/

```

Samples are separated by both ecosystem and according to whether they are 1) compromised versions of benign packages or 2) packages published with malicious intent, those whose primary purpose is to deliver malware.

Each ecosystem subdirectory also contains a manifest.json file, which contains names and sometimes accompanying version data of known malicious packages in that ecosystem. Note that every sample in the dataset is covered by the manifest files, but the converse is generally not true: there are packages mentioned in the manifest files for which the dataset contains no samples.

The manifest.json files are useful for quickly testing whether a given version of a package can be considered malicious:

- If a package is not in the manifest, the test is inconclusive
- Otherwise:

- If the manifest entry is null, the package has malicious intent: all versions can be considered malicious
- Otherwise, the package previously suffered a compromise, and the manifest contains a list of affected versions

## License

https://github.com/DataDog/malicious-software-packages-dataset#license

This dataset is released under the Apache-2.0 license. You're welcome to use it with attribution.

You can cite it using:

```
@misc{OpenSourceDatasetMaliciousSoftwarePackages,
    month     = Mar,
    day       = 20,
    date      = 2023,
    journal   = {Open-Source Dataset of Malicious Software Packages},
    publisher = {Datadog Security Labs},
    url       = https://github.com/datadog/malicious-software-packages-dataset,
}

```

Malicious software packages provided as part of this repository may contain legitimate, licensed code. In that case, the applicable license is the one of the original package, indicated in the metadata of its setup.py file.

## Disclaimers

https://github.com/DataDog/malicious-software-packages-dataset#disclaimers

-

This repository contains actively malicious software that was published by threat actors. Do not run it on your machine.

-

This dataset may suffer from selection bias, as it was mostly identified by a single ruleset ([GuardDog](https://github.com/datadog/guarddog)). As such, it may not accurately represent the landscape of software supply-chain security malware.

## FAQ

https://github.com/DataDog/malicious-software-packages-dataset#faq

### Are you maintaining this dataset?

https://github.com/DataDog/malicious-software-packages-dataset#are-you-maintaining-this-dataset

We will be regularly adding new packages to the dataset.

### How do you know these packages are malicious?

https://github.com/DataDog/malicious-software-packages-dataset#how-do-you-know-these-packages-are-malicious

Every single software package included in this dataset has been manually triaged by a human.

### How are you clustering these packages?

https://github.com/DataDog/malicious-software-packages-dataset#how-are-you-clustering-these-packages

At the time, we did not make available the clustering algorithm we use internally to group similar samples and ease analysis. If you have interest, please reach out at securitylabs@datadoghq.com - we'll be happy to talk!

### Do you accept contributions?

https://github.com/DataDog/malicious-software-packages-dataset#do-you-accept-contributions

At the time, the repository is not accepting contributions. However, if you'd like to share an interesting finding with us, reach out at securitylabs@datadoghq.com!

## Other datasets

https://github.com/DataDog/malicious-software-packages-dataset#other-datasets

https://github.com/lxyeternal/pypi_malregistry and related paper https://lcwj3.github.io/img_cs/pdf/An%20Empirical%20Study%20of%20Malicious%20Code%20In%20PyPI%20Ecosystem.pdf https://github.com/cybertier/Backstabbers-Knife-Collection
