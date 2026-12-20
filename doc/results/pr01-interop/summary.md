# PR01 interop benchmark evidence

Measured on an Arch Linux x86-64 host with Ryzen 5 1600 (6 cores, 12 threads), 15.6 GiB RAM and an ext4 SSD. The load generator, web, sender and Docker PostgreSQL shared this host and used loopback connections. The sweep used Linux 7.3.8, Rust 1.100.1, Python 3.14.10, cryptography 51.0.1, OpenSSL 4.1.1 and PostgreSQL 16.14 from `postgres:16-alpine` digest `sha256:57c72fd2a128e416c7fcc499958864df5301e940bca0a56f58fddf30ffc07777`. PostgreSQL used `fsync=on`, `synchronous_commit=on`, `full_page_writes=on` and `wal_sync_method=fdatasync`.

Both sweeps used the same release fixture and sender. The web binary from main `7c8295c0d7fd95370e99ce0dff7a77c27b1a76f8` was run before the candidate `da2baca3c488d9cb3b01e4c761d818e2824697ad`. Each sweep alternated five pairs with the plain control at each cohort size. The [benchmark guide](../../../bench/interop/README.md) gives the commands and workload. The compressed JSONL files contain per-request timings, PSS readings, verification flags, binary hashes and PostgreSQL counter deltas. The retained records use synthetic inputs and aggregate storage-verification flags.

Each metric cell shows the median and range across runs. Launch latency adds the login and callback HTTP round trips. The write acknowledgment follows a commit in the synthetic sample path. Peak PSS includes the web and live grade sender plus the sample writer where separate. The budgets apply to the 150-client durable sample and combined PSS runs.

| Condition | Clients | Runs | Launch p95 ms | Write p95 ms | Write p99 ms | Peak PSS MiB | Start skew ms | HTTP errors | Timeouts | Unverified | Result |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| main | 50 | 5 | 104.6 (83.1–128.0) | 20.3 (16.7–22.7) | 22.0 (17.7–24.8) | 20.7 (18.4–21.7) | 13.5 (10.0–16.1) | 0 | 0 | 0 | OK |
| plain (main sweep) | 50 | 5 | 45.5 (34.0–50.5) | 16.1 (10.7–19.5) | 19.2 (12.2–21.9) | 13.0 (12.4–13.2) | 13.0 (9.0–17.3) | 0 | 0 | 0 | OK |
| main | 100 | 5 | 182.3 (149.8–189.9) | 30.3 (28.3–38.9) | 33.7 (30.5–42.6) | 24.7 (23.0–25.7) | 26.5 (25.9–32.1) | 0 | 0 | 0 | OK |
| plain (main sweep) | 100 | 5 | 73.2 (60.8–94.5) | 33.1 (23.0–40.1) | 34.6 (24.1–41.7) | 14.5 (14.2–14.8) | 35.4 (21.1–44.5) | 0 | 0 | 0 | OK |
| main | 150 | 5 | 231.6 (228.1–482.3) | 46.7 (44.0–47.4) | 50.1 (46.8–50.2) | 28.6 (26.6–29.4) | 45.0 (37.2–68.6) | 0 | 0 | 0 | OK |
| plain (main sweep) | 150 | 5 | 120.6 (85.2–136.7) | 49.7 (44.3–54.5) | 55.7 (46.7–59.4) | 15.8 (15.6–16.3) | 65.8 (49.9–84.0) | 0 | 0 | 0 | OK |
| candidate | 50 | 5 | 109.8 (81.3–141.1) | 17.1 (16.0–49.6) | 19.7 (17.2–50.3) | 21.1 (18.4–22.0) | 13.4 (10.6–14.9) | 0 | 0 | 0 | OK |
| plain (candidate sweep) | 50 | 5 | 34.3 (30.6–39.2) | 13.2 (10.0–13.5) | 14.8 (11.4–16.1) | 13.2 (12.3–13.7) | 11.5 (10.2–14.9) | 0 | 0 | 0 | OK |
| candidate | 100 | 5 | 177.7 (145.2–185.4) | 33.1 (30.7–66.0) | 34.9 (34.1–69.0) | 24.8 (23.5–26.0) | 27.2 (19.5–28.9) | 0 | 0 | 0 | OK |
| plain (candidate sweep) | 100 | 5 | 60.9 (58.2–80.8) | 29.8 (22.1–35.1) | 31.3 (22.6–37.7) | 14.6 (14.5–14.9) | 24.8 (21.5–28.9) | 0 | 0 | 0 | OK |
| candidate | 150 | 5 | 265.1 (251.0–502.8) | 59.1 (45.1–70.6) | 63.7 (47.7–78.3) | 29.4 (26.7–30.8) | 52.8 (44.0–58.9) | 0 | 0 | 0 | OK |
| plain (candidate sweep) | 150 | 5 | 128.2 (86.6–142.2) | 46.0 (35.4–50.3) | 47.2 (38.1–51.8) | 17.0 (15.5–17.7) | 69.0 (36.1–81.6) | 0 | 0 | 0 | OK |

All 60 rounds passed correctness checks across 18,000 HTTP workload requests.
The driver verified 3,000 LTI sessions, 3,000 durable sample payloads and 60
sender readbacks of 95 after both updates. All ten 150-client durable rounds
met both limits. The highest candidate write p95 was 70.6 ms and the highest
candidate combined PSS was 30.8 MiB including the sample writer. The web and
sender alone peaked at 19.9 MiB for the candidate and 20.1 MiB for main.

The 150-client write p95 ranges overlapped with the plain handler in both
sweeps. This comparison was inconclusive for the cost of the durable
transaction. At 150 clients the median PostgreSQL WAL sync time per round
was 142.4 ms on main and 182.8 ms on the candidate. The median elapsed round
time for the candidate was 1,521 ms including the sender’s delay between its
two scores. The shared-host measurements cover the local launch and synthetic
sample paths.
