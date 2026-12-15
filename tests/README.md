# Testing rbfrt

Run the fast suites from the repository root with a stable Rust toolchain.

```sh
cargo test
cargo test --all-features
```

These commands run unit tests, documentation examples and a loopback BF Runtime
server on ephemeral TCP ports. The all-feature run also checks the Thrift
multiplexed protocol on a local socket. Neither command needs a switch or Docker.
The small [schema](../src/tests/schema.json) contains the fields used from the
compiled test pipeline. The model tests load the complete schema from the running switch.

## Software model

On Linux x86-64 with Docker and GNU timeout, run either target independently.

```sh
tests/ci/run-model.sh tofino
tests/ci/run-model.sh tofino2
```

The first run downloads several GB of compiler and runtime images. The scripts use
the UniCorn-P4 compiler and network simulator, following the
[P4TG CI approach](https://github.com/uni-tue-kn/P4TG/tree/main/tests/ci).
The [P4 program](p4/rbfrt_test.p4) is self-contained. No SDE installation,
workshop checkout, external switch or configuration file is needed.

Each run starts a disposable switch and publishes BF Runtime on a random loopback
port. Only the simulator container needs NET_ADMIN and NET_RAW to create virtual
Ethernet pairs and inject frames. The harness waits for supervisor readiness,
runs the ignored tests serially and removes the container on exit. On failure,
it prints the model logs. **Use the script for these tests.** They clear ports and
tables and must never target a production switch.

The read probe logs the number of entities in each gRPC message before comparing
the totals with repeated public API reads. It checks completeness and completion,
without requiring a particular message count. The blackbox suite checks table
operations, batch error recovery, registers, ports, digests and packet forwarding.
EtherTypes 0x88b5 through 0x88b8 select exact, LPM, ternary and range tests.
The first four payload bytes hold the lookup value. Random trailing bytes
distinguish each transmitted frame from older traffic.

To reuse compiled artifacts while developing, choose an empty output directory.

```sh
tests/ci/compile-p4.sh tofino target/bundle
tests/ci/run-model.sh tofino target/bundle
```

The [build workflow](../.github/workflows/build.yml) requires Rust checks and
both target jobs to succeed before the aggregate `build` check passes.
