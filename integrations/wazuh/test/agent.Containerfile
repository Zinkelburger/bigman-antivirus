# Test-only image: the official Wazuh agent image plus what a laptop has and the
# container lacks, so the pack can be proven without touching the host.
#
# - systemd-journald, systemd-cat and journalctl, so the container has its own
#   journal (the agent reads it exactly as it reads a laptop's journal).
# - Three ordinary users (uid 1000-1002) whose home folders hold file-sink exports.
# - /usr/bin/bigmand: a copy of the Python interpreter, used only to send sample
#   records through the native journal protocol. journald stamps _EXE from the
#   sending process, so records sent this way carry _EXE=/usr/bin/bigmand, as the
#   real daemon's would, and records sent any other way do not.
#
# Never deploy this image: it exists for integrations/wazuh/test/run.py.
ARG WAZUH_VERSION=4.14.10
FROM docker.io/wazuh/wazuh-agent:${WAZUH_VERSION}

RUN dnf install -y --setopt=install_weak_deps=False systemd \
 && dnf clean all \
 && useradd -u 1000 -m alice \
 && useradd -u 1001 -m bob \
 && useradd -u 1002 -m carol \
 && cp "$(readlink -f /usr/bin/python3)" /usr/bin/bigmand \
 && mkdir -p /var/log/journal /etc/services.d/journald \
 && printf '%s\n' \
      '#!/bin/sh' \
      '# journald runs as an s6 service next to the agent services.' \
      '[ -s /etc/machine-id ] || systemd-machine-id-setup >/dev/null 2>&1' \
      'mkdir -p /run/systemd/journal' \
      'exec /usr/lib/systemd/systemd-journald' \
      > /etc/services.d/journald/run \
 && chmod 0755 /etc/services.d/journald/run

LABEL org.bigman.purpose="Wazuh pack test agent; not for deployment"
