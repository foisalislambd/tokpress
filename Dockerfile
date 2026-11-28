# Minimal runtime image for tokpress.
#
# Release binaries are built on Ubuntu 24.04 (glibc 2.39+), so this image
# matches that base. The build context must contain the pre-built Linux
# binaries as:
#   binaries/amd64/tokpress
#   binaries/arm64/tokpress
# Docker Buildx sets TARGETARCH to amd64 or arm64.
#
# The certs stage runs on the build platform so a multi-arch build does
# not need QEMU; the final stage has no RUN steps.

FROM --platform=$BUILDPLATFORM ubuntu:24.04 AS certs
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

FROM ubuntu:24.04
ARG TARGETARCH
ARG VERSION=1.0.0

COPY --from=certs /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --chmod=0755 binaries/${TARGETARCH}/tokpress /usr/local/bin/tokpress

LABEL org.opencontainers.image.title="tokpress" \
      org.opencontainers.image.description="Compress LLM tool output and logs — fewer tokens, every error kept." \
      org.opencontainers.image.source="https://github.com/foisalislambd/tokpress" \
      org.opencontainers.image.url="https://github.com/foisalislambd/tokpress" \
      org.opencontainers.image.documentation="https://github.com/foisalislambd/tokpress#readme" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${VERSION}"

WORKDIR /tmp
USER nobody
ENTRYPOINT ["/usr/local/bin/tokpress"]
CMD ["--help"]
