# PR01 interop benchmark

Run on Linux with Docker, Rust from `rust-toolchain.toml`, Python 3.11+, Python
`cryptography` and OpenSSL. Use a dedicated disposable PostgreSQL instance.
The driver creates and drops one database per sweep. It installs the checked-in
migrations and a logged sample table in that database.

```sh
docker run -d --rm --name repldelta-interop-pg -p 127.0.0.1:15439:5432 \
  -e POSTGRES_PASSWORD=interop postgres:16-alpine \
  -c track_io_timing=on -c track_wal_io_timing=on
export INTEROP_PG_ROOT=postgresql://postgres:interop@127.0.0.1:15439
until docker exec repldelta-interop-pg pg_isready -U postgres; do sleep 1; done

BASELINE_SRC="$(mktemp -d)"
BASELINE_TARGET="$(mktemp -d)"
RESULTS="$(mktemp -d)"
git archive 7c8295c | tar -x -C "$BASELINE_SRC"
CARGO_TARGET_DIR="$BASELINE_TARGET" cargo build --release --locked \
  --manifest-path "$BASELINE_SRC/Cargo.toml" -p repldelta-web \
  --bin repldelta-web --example synthetic_ags
cargo build --release --locked -p repldelta-web --bin repldelta-web \
  --example synthetic_ags --example interop_fixture

python3 bench/interop/interop.py --pg-container repldelta-interop-pg \
  --variant main --revision 7c8295c --out "$RESULTS/main.jsonl" \
  --web "$BASELINE_TARGET/release/repldelta-web" \
  --sender "$BASELINE_TARGET/release/examples/synthetic_ags" \
  --fixture target/release/examples/interop_fixture

python3 bench/interop/interop.py --pg-container repldelta-interop-pg \
  --variant candidate --revision "$(git rev-parse HEAD)" --out "$RESULTS/candidate.jsonl" \
  --web target/release/repldelta-web \
  --sender "$BASELINE_TARGET/release/examples/synthetic_ags" \
  --fixture target/release/examples/interop_fixture

python3 bench/interop/summarize.py "$RESULTS/"{main,candidate}.jsonl
docker stop repldelta-interop-pg
```

Use a full candidate commit or an explicit source fingerprint in `--revision`.
Run the main sweep before the candidate. Each sweep pairs the web binary with
the plain control five times at 50, 100 and 150 concurrent synthetic learners.
Each condition sends simultaneous bursts for login, signed callback and a
distinct 10 KiB payload. The launch metric adds the two server HTTP round trips
for each learner. It excludes token generation, browser rendering and Moodle
sign-in. Requests use loopback HTTP to the listeners behind the tool’s usual
HTTPS boundary. Each sends a fresh HTTP connection.

The plain fixture parses each request and serves the two launch responses and
the sample acknowledgment without database effects. For the LTI condition the
external web release binary handles login and callback. The fixture’s write
handler commits its own logged PostgreSQL transaction before acknowledging.
The driver checks every committed session, launch challenge consumption and
sample digest after each round. Sample writes are synthetic. Main and candidate
have no product sample-write endpoint or receipt endpoint.

A separate release `synthetic_ags` process uses a persisted synthetic grant and
a local, CA-verified TLS platform to send scores 40 and 95 and read back 95.
The fixture holds the first score response during the three bursts to ensure
sender overlap. The sampler reads per-process PSS in the same interval from
`/proc/<pid>/smaps_rollup`. It samples at burst release, at completion and
periodically in between. Peak PSS includes the web, sender and sample writer
when separate. PostgreSQL, load generator and TLS fixture are outside that
process boundary. The raw file retains phase-tagged samples and client start
offsets in nanoseconds, database counter deltas and verification flags. The
summary gives the median and range of per-run nearest-rank percentiles, with
flags for incorrect or incomplete rounds and the 150-client budgets.
