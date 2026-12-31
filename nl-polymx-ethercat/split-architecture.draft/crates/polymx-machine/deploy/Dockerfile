# PolyMX's server and the debug panel in one image. Built by `pack.sh`, from the workspace's root.
FROM rust:1.99.1-slim-bookworm AS build
RUN apt-get update && apt-get install --yes --no-install-recommends protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY . .
# Empty: as many jobs as the computer has cores.
ARG JOBS
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/build/target \
    cargo build --locked --release ${JOBS:+--jobs $JOBS} -p polymx-machine -p ethercat-debug-panel --bins \
    && mkdir /out && cp target/release/polymx-server target/release/ethercat-debug-panel /out/ \
    && target/release/polymx-translate crates/polymx-machine/config-0.0.5 > /out/machine.toml \
    && cargo build --locked --release ${JOBS:+--jobs $JOBS} -p ethercat-driver-recorder --bins \
    && cp target/release/polymx-server-recording /out/

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=build /out/polymx-server /out/polymx-server-recording /out/ethercat-debug-panel /usr/local/bin/
COPY --from=build /out/machine.toml ./
COPY crates/polymx-machine/polymx-schematic.svg ./
CMD ["polymx-server", "--help"]
