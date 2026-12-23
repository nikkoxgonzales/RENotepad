# Kani runs on Linux and macOS only, so the proofs run in a container.
FROM rust:1-bookworm
RUN cargo install --locked kani-verifier && cargo kani setup
ENV CARGO_TARGET_DIR=/tmp/target
WORKDIR /src/proofs
CMD ["sh", "-c", "cargo test --release every_state -- --nocapture && cargo kani -j 3 --output-format terse"]
