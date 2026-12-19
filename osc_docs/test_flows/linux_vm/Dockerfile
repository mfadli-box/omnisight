FROM ubuntu:24.04@sha256:b70dd3c4c01054b2d52f59986b17a9b070612a0a8eee1bc8a8dde885bd120e18 AS guest
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends systemd-sysv udev linux-image-virtual initramfs-tools zstd python3 openssl iproute2 && apt-get clean && rm -rf /var/lib/apt/lists/*
RUN echo virtio_blk >> /etc/initramfs-tools/modules && update-initramfs -u -k all && mkdir -p /usr/local/bin /root/osc_docs/secrets && chmod 700 /root/osc_docs/secrets
FROM ubuntu:24.04@sha256:b70dd3c4c01054b2d52f59986b17a9b070612a0a8eee1bc8a8dde885bd120e18
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends qemu-system-x86 e2fsprogs && apt-get clean && rm -rf /var/lib/apt/lists/*
COPY --from=guest / /guest
