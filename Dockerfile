# Static musl binaries are copied in by the release workflow.
FROM scratch
ARG TARGETARCH
COPY bin/scant-linux-${TARGETARCH} /usr/local/bin/scant
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/scant"]
